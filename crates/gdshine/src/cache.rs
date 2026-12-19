//! Persistent result cache for `check` and `format`.
//!
//! Each workspace gets one compact binary file in the user's cache directory, holding per-file results keyed by
//! canonical path and validated against the file's metadata, the metadata of every `#include` it resolved, the active
//! configuration, and the gdshine binary itself. Cache I/O errors are ignored so a read-only or unavailable cache
//! directory never breaks a run.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rustc_hash::FxHashMap;

/// Magic header for gdshine cache files.
const MAGIC: &[u8; 8] = b"GDSHINE\0";
/// Bump whenever the on-disk layout or semantics of cached payloads change.
const FORMAT_VERSION: u32 = 1;
/// Cap entries per workspace cache file so long-lived directories don't grow unboundedly.
const MAX_CACHE_ENTRIES: usize = 50_000;

const DEP_UNKNOWN: u8 = 0;
const DEP_VALID: u8 = 1;
const DEP_INVALID: u8 = 2;

/// Which command a cache file belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheKind {
	Check,
	Format,
}

impl CacheKind {
	fn prefix(self) -> &'static str {
		match self {
			Self::Check => "check",
			Self::Format => "format",
		}
	}
}

/// File metadata used to detect edits without reading the file's contents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileStamp {
	len: u64,
	mtime_secs: i64,
	mtime_nanos: u32,
	ctime_secs: i64,
	ctime_nanos: u32,
	inode: u64,
}

impl FileStamp {
	pub fn from_path(path: &Path) -> Option<Self> {
		let metadata = fs::metadata(path).ok()?;
		Self::from_metadata(&metadata)
	}

	pub fn from_metadata(metadata: &fs::Metadata) -> Option<Self> {
		let (mtime_secs, mtime_nanos) = system_time_parts(metadata.modified().ok()?);
		#[cfg(unix)]
		let (ctime_secs, ctime_nanos, inode) = {
			use std::os::unix::fs::MetadataExt;
			(
				metadata.ctime(),
				u32::try_from(metadata.ctime_nsec()).unwrap_or(0),
				metadata.ino(),
			)
		};
		#[cfg(not(unix))]
		let (ctime_secs, ctime_nanos, inode) = (0_i64, 0_u32, 0_u64);

		Some(Self {
			len: metadata.len(),
			mtime_secs,
			mtime_nanos,
			ctime_secs,
			ctime_nanos,
			inode,
		})
	}

	fn write_to(&self, buffer: &mut Vec<u8>) {
		buffer.extend_from_slice(&self.len.to_le_bytes());
		buffer.extend_from_slice(&self.mtime_secs.to_le_bytes());
		buffer.extend_from_slice(&self.mtime_nanos.to_le_bytes());
		buffer.extend_from_slice(&self.ctime_secs.to_le_bytes());
		buffer.extend_from_slice(&self.ctime_nanos.to_le_bytes());
		buffer.extend_from_slice(&self.inode.to_le_bytes());
	}

	fn read_from(reader: &mut Reader<'_>) -> Option<Self> {
		Some(Self {
			len: reader.read_u64()?,
			mtime_secs: reader.read_i64()?,
			mtime_nanos: reader.read_u32()?,
			ctime_secs: reader.read_i64()?,
			ctime_nanos: reader.read_u32()?,
			inode: reader.read_u64()?,
		})
	}
}

fn system_time_parts(time: SystemTime) -> (i64, u32) {
	match time.duration_since(UNIX_EPOCH) {
		Ok(duration) => (
			i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
			duration.subsec_nanos(),
		),
		Err(error) => {
			let duration = error.duration();
			(
				-i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
				duration.subsec_nanos(),
			)
		}
	}
}

/// Reads a UTF-8 file and captures its metadata from the same open handle, avoiding a second `stat` syscall.
pub fn read_to_string_with_stamp(path: &Path) -> std::io::Result<(String, Option<FileStamp>)> {
	let mut file = fs::File::open(path)?;
	let metadata = file.metadata()?;
	let capacity = usize::try_from(metadata.len()).unwrap_or(0);
	let mut text = String::with_capacity(capacity);
	file.read_to_string(&mut text)?;
	Ok((text, FileStamp::from_metadata(&metadata)))
}

/// Identifies the running gdshine binary so upgrades and local rebuilds invalidate old cache files.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BinaryFingerprint {
	version: String,
	exe_len: u64,
	exe_mtime_secs: i64,
	exe_mtime_nanos: u32,
}

impl BinaryFingerprint {
	fn current() -> Self {
		let (exe_len, exe_mtime_secs, exe_mtime_nanos) = std::env::current_exe()
			.ok()
			.and_then(|path| fs::metadata(path).ok())
			.and_then(|metadata| {
				let (secs, nanos) = system_time_parts(metadata.modified().ok()?);
				Some((metadata.len(), secs, nanos))
			})
			.unwrap_or((0, 0, 0));

		Self {
			version: env!("CARGO_PKG_VERSION").to_owned(),
			exe_len,
			exe_mtime_secs,
			exe_mtime_nanos,
		}
	}

	fn write_to(&self, buffer: &mut Vec<u8>) {
		write_str(buffer, &self.version);
		buffer.extend_from_slice(&self.exe_len.to_le_bytes());
		buffer.extend_from_slice(&self.exe_mtime_secs.to_le_bytes());
		buffer.extend_from_slice(&self.exe_mtime_nanos.to_le_bytes());
	}

	fn read_from(reader: &mut Reader<'_>) -> Option<Self> {
		Some(Self {
			version: reader.read_string()?,
			exe_len: reader.read_u64()?,
			exe_mtime_secs: reader.read_i64()?,
			exe_mtime_nanos: reader.read_u32()?,
		})
	}
}

/// A payload type that can be stored in a [`Cache`].
pub trait CacheValue: Sized {
	fn write_to(&self, buffer: &mut Vec<u8>);
	fn read_from(reader: &mut Reader<'_>) -> Option<Self>;
}

/// Cached result of checking one shader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckEntry {
	pub enabled_rules_mask: u64,
	pub output_format: u8,
	/// Path as displayed in `output`. Empty when `problem_count == 0`.
	pub display_path: String,
	pub problem_count: u32,
	pub output: String,
}

impl CacheValue for CheckEntry {
	fn write_to(&self, buffer: &mut Vec<u8>) {
		buffer.extend_from_slice(&self.enabled_rules_mask.to_le_bytes());
		buffer.push(self.output_format);
		buffer.extend_from_slice(&self.problem_count.to_le_bytes());
		if self.problem_count > 0 {
			write_str(buffer, &self.display_path);
			write_str(buffer, &self.output);
		}
	}

	fn read_from(reader: &mut Reader<'_>) -> Option<Self> {
		let enabled_rules_mask = reader.read_u64()?;
		let output_format = reader.read_u8()?;
		let problem_count = reader.read_u32()?;
		let (display_path, output) = if problem_count > 0 {
			(reader.read_string()?, reader.read_string()?)
		} else {
			(String::new(), String::new())
		};
		Some(Self {
			enabled_rules_mask,
			output_format,
			display_path,
			problem_count,
			output,
		})
	}
}

/// Cached result of formatting one shader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatEntry {
	Unchanged,
	Changed,
	Skipped,
	Failed { display_path: String, message: String },
}

impl CacheValue for FormatEntry {
	fn write_to(&self, buffer: &mut Vec<u8>) {
		match self {
			Self::Unchanged => buffer.push(0),
			Self::Changed => buffer.push(1),
			Self::Skipped => buffer.push(2),
			Self::Failed { display_path, message } => {
				buffer.push(3);
				write_str(buffer, display_path);
				write_str(buffer, message);
			}
		}
	}

	fn read_from(reader: &mut Reader<'_>) -> Option<Self> {
		match reader.read_u8()? {
			0 => Some(Self::Unchanged),
			1 => Some(Self::Changed),
			2 => Some(Self::Skipped),
			3 => Some(Self::Failed {
				display_path: reader.read_string()?,
				message: reader.read_string()?,
			}),
			_ => None,
		}
	}
}

struct StoredEntry<V> {
	stamp: FileStamp,
	dep_indices: Vec<u32>,
	value: V,
}

struct PendingEntry<V> {
	stamp: FileStamp,
	deps: Vec<(PathBuf, FileStamp)>,
	value: V,
}

/// An update to apply to the cache after a cache miss.
pub enum CacheUpdate<V> {
	Put {
		canonical_path: String,
		stamp: FileStamp,
		dependencies: Vec<PathBuf>,
		value: V,
	},
	/// Remove any stale entry for a file that can no longer be cached (e.g. unreadable or missing include).
	Remove { canonical_path: String },
}

/// A workspace's loaded result cache.
pub struct Cache<V> {
	maybe_path: Option<PathBuf>,
	fingerprint: BinaryFingerprint,
	dependencies: Vec<(PathBuf, FileStamp)>,
	dep_states: Vec<AtomicU8>,
	entries: FxHashMap<String, StoredEntry<V>>,
}

impl<V: CacheValue> Cache<V> {
	/// A disabled cache that never hits and never writes to disk.
	pub fn disabled() -> Self {
		Self {
			maybe_path: None,
			fingerprint: BinaryFingerprint {
				version: String::new(),
				exe_len: 0,
				exe_mtime_secs: 0,
				exe_mtime_nanos: 0,
			},
			dependencies: Vec::new(),
			dep_states: Vec::new(),
			entries: FxHashMap::default(),
		}
	}

	/// Loads the cache for `workspace_key` and `kind`, or starts empty if none exists or it is stale/corrupt.
	pub fn load(workspace_key: &Path, kind: CacheKind) -> Self {
		let Some(directory) = cache_directory() else {
			return Self::disabled();
		};
		Self::load_in(&directory, workspace_key, kind)
	}

	/// Loads the cache from a specific cache directory.
	pub fn load_in(directory: &Path, workspace_key: &Path, kind: CacheKind) -> Self {
		let path = cache_file_path_in(directory, workspace_key, kind);
		let fingerprint = BinaryFingerprint::current();
		let mut cache = Self {
			maybe_path: Some(path),
			fingerprint,
			dependencies: Vec::new(),
			dep_states: Vec::new(),
			entries: FxHashMap::default(),
		};

		if let Some(cache_path) = &cache.maybe_path
			&& let Ok(bytes) = fs::read(cache_path)
		{
			cache.decode(&bytes);
		}
		cache
	}

	pub fn is_enabled(&self) -> bool {
		self.maybe_path.is_some()
	}

	pub fn is_empty(&self) -> bool {
		self.entries.is_empty()
	}

	/// Returns the cached value for `canonical_path` if the file at `path` and every include it depended on still
	/// match their recorded metadata.
	pub fn get(&self, path: &Path, canonical_path: &Path) -> Option<&V> {
		let key = canonical_path.to_str()?;
		let entry = self.entries.get(key)?;
		let current_stamp = FileStamp::from_path(path)?;
		if entry.stamp != current_stamp {
			return None;
		}
		for &dep_index in &entry.dep_indices {
			if !self.is_dependency_valid(dep_index as usize) {
				return None;
			}
		}
		Some(&entry.value)
	}

	fn is_dependency_valid(&self, index: usize) -> bool {
		let Some(state) = self.dep_states.get(index) else {
			return false;
		};
		match state.load(Ordering::Relaxed) {
			DEP_VALID => true,
			DEP_INVALID => false,
			_ => {
				let is_valid = self
					.dependencies
					.get(index)
					.is_some_and(|(path, stamp)| FileStamp::from_path(path).is_some_and(|current| current == *stamp));
				state.store(if is_valid { DEP_VALID } else { DEP_INVALID }, Ordering::Relaxed);
				is_valid
			}
		}
	}

	/// Merges `updates` into the cache and writes it atomically if anything changed.
	pub fn save(&mut self, updates: Vec<CacheUpdate<V>>) {
		let Some(cache_path) = self.maybe_path.clone() else {
			return;
		};
		if updates.is_empty() {
			return;
		}

		// Keep existing entries' recorded dependency stamps separate from fresh stamps read for updated entries, so a
		// newly modified include never inherits its stale stamp from an unvisited entry.
		let mut fresh_dep_stamps: FxHashMap<PathBuf, Option<FileStamp>> = FxHashMap::default();
		let mut changed = false;

		let old_deps = std::mem::take(&mut self.dependencies);
		let mut pending_entries: FxHashMap<String, PendingEntry<V>> = FxHashMap::default();
		pending_entries.reserve(self.entries.len() + updates.len());
		for (key, entry) in self.entries.drain() {
			let mut deps = Vec::with_capacity(entry.dep_indices.len());
			let mut all_known = true;
			for index in entry.dep_indices {
				if let Some((path, stamp)) = old_deps.get(index as usize) {
					deps.push((path.clone(), *stamp));
				} else {
					all_known = false;
					break;
				}
			}
			if all_known {
				pending_entries.insert(
					key,
					PendingEntry {
						stamp: entry.stamp,
						deps,
						value: entry.value,
					},
				);
			}
		}

		for update in updates {
			match update {
				CacheUpdate::Put {
					canonical_path,
					stamp,
					dependencies,
					value,
				} => {
					let mut resolved_deps = Vec::with_capacity(dependencies.len());
					let mut all_valid = true;
					for dep_path in dependencies {
						let maybe_stamp = *fresh_dep_stamps
							.entry(dep_path.clone())
							.or_insert_with(|| FileStamp::from_path(&dep_path));
						if let Some(dep_stamp) = maybe_stamp {
							resolved_deps.push((dep_path, dep_stamp));
						} else {
							all_valid = false;
							break;
						}
					}
					if all_valid {
						pending_entries.insert(
							canonical_path,
							PendingEntry {
								stamp,
								deps: resolved_deps,
								value,
							},
						);
						changed = true;
					} else if pending_entries.remove(&canonical_path).is_some() {
						changed = true;
					}
				}
				CacheUpdate::Remove { canonical_path } => {
					if pending_entries.remove(&canonical_path).is_some() {
						changed = true;
					}
				}
			}
		}

		if !changed {
			return;
		}

		let (new_deps, final_entries) = compact_entries(pending_entries);
		let bytes = encode(&self.fingerprint, &new_deps, &final_entries);
		write_atomically(&cache_path, &bytes);
	}

	fn decode(&mut self, bytes: &[u8]) {
		let mut reader = Reader::new(bytes);
		if reader.read_bytes(MAGIC.len()) != Some(MAGIC.as_slice()) {
			return;
		}
		if reader.read_u32() != Some(FORMAT_VERSION) {
			return;
		}
		let Some(fingerprint) = BinaryFingerprint::read_from(&mut reader) else {
			return;
		};
		if fingerprint != self.fingerprint {
			return;
		}

		let Some(dep_count) = reader.read_u32() else {
			return;
		};
		let dep_count = dep_count as usize;
		let mut dependencies = Vec::with_capacity(dep_count.min(1024));
		for _ in 0..dep_count {
			let Some(path) = reader.read_string() else {
				return;
			};
			let Some(stamp) = FileStamp::read_from(&mut reader) else {
				return;
			};
			dependencies.push((PathBuf::from(path), stamp));
		}

		let Some(entry_count) = reader.read_u32() else {
			return;
		};
		let entry_count = (entry_count as usize).min(MAX_CACHE_ENTRIES);
		let mut entries = FxHashMap::default();
		entries.reserve(entry_count);
		for _ in 0..entry_count {
			let Some(key) = reader.read_string() else {
				return;
			};
			let Some(stamp) = FileStamp::read_from(&mut reader) else {
				return;
			};
			let Some(dep_len) = reader.read_u32() else {
				return;
			};
			let mut dep_indices = Vec::with_capacity((dep_len as usize).min(64));
			for _ in 0..dep_len {
				let Some(index) = reader.read_u32() else {
					return;
				};
				if (index as usize) >= dependencies.len() {
					return;
				}
				dep_indices.push(index);
			}
			let Some(value) = V::read_from(&mut reader) else {
				return;
			};
			entries.insert(
				key,
				StoredEntry {
					stamp,
					dep_indices,
					value,
				},
			);
		}

		if !reader.is_empty() {
			return;
		}

		self.dep_states = (0..dependencies.len()).map(|_| AtomicU8::new(DEP_UNKNOWN)).collect();
		self.dependencies = dependencies;
		self.entries = entries;
	}
}

type CompactEntry<V> = (String, FileStamp, Vec<u32>, V);

/// Rebuilds a deduplicated dependency table and maps each entry's dependencies to indices into it.
fn compact_entries<V>(
	pending_entries: FxHashMap<String, PendingEntry<V>>,
) -> (Vec<(PathBuf, FileStamp)>, Vec<CompactEntry<V>>) {
	let mut new_deps: Vec<(PathBuf, FileStamp)> = Vec::new();
	let mut dep_index_by_key: FxHashMap<(PathBuf, FileStamp), u32> = FxHashMap::default();
	let mut final_entries: Vec<CompactEntry<V>> = Vec::with_capacity(pending_entries.len().min(MAX_CACHE_ENTRIES));
	for (key, PendingEntry { stamp, deps, value }) in pending_entries.into_iter().take(MAX_CACHE_ENTRIES) {
		let mut indices = Vec::with_capacity(deps.len());
		let mut ok = true;
		for dep in deps {
			if let Some(&index) = dep_index_by_key.get(&dep) {
				indices.push(index);
			} else if let Ok(index) = u32::try_from(new_deps.len()) {
				new_deps.push(dep.clone());
				dep_index_by_key.insert(dep, index);
				indices.push(index);
			} else {
				ok = false;
				break;
			}
		}
		if ok {
			final_entries.push((key, stamp, indices, value));
		}
	}
	(new_deps, final_entries)
}

fn encode<V: CacheValue>(
	fingerprint: &BinaryFingerprint,
	dependencies: &[(PathBuf, FileStamp)],
	entries: &[(String, FileStamp, Vec<u32>, V)],
) -> Vec<u8> {
	let mut buffer = Vec::with_capacity(entries.len() * 96 + dependencies.len() * 96 + 64);
	buffer.extend_from_slice(MAGIC);
	buffer.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
	fingerprint.write_to(&mut buffer);

	let dep_count = u32::try_from(dependencies.len()).unwrap_or(u32::MAX);
	buffer.extend_from_slice(&dep_count.to_le_bytes());
	for (path, stamp) in dependencies.iter().take(dep_count as usize) {
		write_str(&mut buffer, &path.to_string_lossy());
		stamp.write_to(&mut buffer);
	}

	let entry_count = u32::try_from(entries.len()).unwrap_or(u32::MAX);
	buffer.extend_from_slice(&entry_count.to_le_bytes());
	for (key, stamp, dep_indices, value) in entries.iter().take(entry_count as usize) {
		write_str(&mut buffer, key);
		stamp.write_to(&mut buffer);
		let dep_len = u32::try_from(dep_indices.len()).unwrap_or(u32::MAX);
		buffer.extend_from_slice(&dep_len.to_le_bytes());
		for &index in dep_indices.iter().take(dep_len as usize) {
			buffer.extend_from_slice(&index.to_le_bytes());
		}
		value.write_to(&mut buffer);
	}

	buffer
}

fn write_atomically(path: &Path, bytes: &[u8]) {
	static COUNTER: AtomicU8 = AtomicU8::new(0);
	let Some(parent) = path.parent() else {
		return;
	};
	if fs::create_dir_all(parent).is_err() {
		return;
	}
	let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
		return;
	};
	let nonce = COUNTER.fetch_add(1, Ordering::Relaxed);
	let temp_path = parent.join(format!("{file_name}.tmp-{}-{nonce}", std::process::id()));
	if fs::write(&temp_path, bytes).is_err() {
		let _ = fs::remove_file(&temp_path);
		return;
	}
	if fs::rename(&temp_path, path).is_err() {
		let _ = fs::remove_file(&temp_path);
	}
}

fn cache_file_path_in(directory: &Path, workspace_key: &Path, kind: CacheKind) -> PathBuf {
	let bytes = workspace_key.as_os_str().as_encoded_bytes();
	let hash_a = fnv1a_64(bytes, 0xcbf2_9ce4_8422_2325);
	let hash_b = fnv1a_64(bytes, 0x8422_2325_cbf2_9ce4);
	directory.join(format!("{}-{hash_a:016x}{hash_b:016x}.bin", kind.prefix()))
}

fn cache_directory() -> Option<PathBuf> {
	if let Some(custom) = std::env::var_os("GDSHINE_CACHE_DIR").filter(|value| !value.is_empty()) {
		return Some(PathBuf::from(custom));
	}

	#[cfg(target_os = "macos")]
	{
		std::env::var_os("HOME")
			.filter(|value| !value.is_empty())
			.map(|home| PathBuf::from(home).join("Library/Caches/gdshine"))
	}
	#[cfg(windows)]
	{
		std::env::var_os("LOCALAPPDATA")
			.filter(|value| !value.is_empty())
			.or_else(|| std::env::var_os("TEMP").filter(|value| !value.is_empty()))
			.map(|base| PathBuf::from(base).join("gdshine").join("cache"))
	}
	#[cfg(not(any(target_os = "macos", windows)))]
	{
		std::env::var_os("XDG_CACHE_HOME")
			.filter(|value| !value.is_empty())
			.map(PathBuf::from)
			.or_else(|| {
				std::env::var_os("HOME")
					.filter(|value| !value.is_empty())
					.map(|home| PathBuf::from(home).join(".cache"))
			})
			.map(|base| base.join("gdshine"))
	}
}

fn fnv1a_64(bytes: &[u8], offset_basis: u64) -> u64 {
	const PRIME: u64 = 0x0100_0000_01b3;
	let mut hash = offset_basis;
	for &byte in bytes {
		hash ^= u64::from(byte);
		hash = hash.wrapping_mul(PRIME);
	}
	hash
}

fn write_str(buffer: &mut Vec<u8>, text: &str) {
	let len = u32::try_from(text.len()).unwrap_or(u32::MAX);
	buffer.extend_from_slice(&len.to_le_bytes());
	buffer.extend_from_slice(&text.as_bytes()[..len as usize]);
}

/// Cursor over a cache buffer for safe, bounds-checked decoding.
pub struct Reader<'a> {
	bytes: &'a [u8],
}

impl<'a> Reader<'a> {
	fn new(bytes: &'a [u8]) -> Self {
		Self { bytes }
	}

	fn is_empty(&self) -> bool {
		self.bytes.is_empty()
	}

	fn read_bytes(&mut self, len: usize) -> Option<&'a [u8]> {
		let (head, rest) = self.bytes.split_at_checked(len)?;
		self.bytes = rest;
		Some(head)
	}

	pub fn read_u8(&mut self) -> Option<u8> {
		let bytes = self.read_bytes(1)?;
		Some(bytes[0])
	}

	pub fn read_u32(&mut self) -> Option<u32> {
		let bytes: [u8; 4] = self.read_bytes(4)?.try_into().ok()?;
		Some(u32::from_le_bytes(bytes))
	}

	pub fn read_u64(&mut self) -> Option<u64> {
		let bytes: [u8; 8] = self.read_bytes(8)?.try_into().ok()?;
		Some(u64::from_le_bytes(bytes))
	}

	pub fn read_i64(&mut self) -> Option<i64> {
		let bytes: [u8; 8] = self.read_bytes(8)?.try_into().ok()?;
		Some(i64::from_le_bytes(bytes))
	}

	pub fn read_string(&mut self) -> Option<String> {
		let len = self.read_u32()? as usize;
		let bytes = self.read_bytes(len)?;
		std::str::from_utf8(bytes).ok().map(str::to_owned)
	}
}

#[cfg(test)]
#[path = "cache.test.rs"]
mod tests;
