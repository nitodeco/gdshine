# Contributors guidelines

This document summarizes the most important points for people interested in contributing to gdshine, especially via bug reports or pull requests.

## Table of contents

- [Reporting bugs](#reporting-bugs)
- [Proposing features or improvements](#proposing-features-or-improvements)
- [Contributing pull requests](#contributing-pull-requests)
- [Communicating with developers](#communicating-with-developers)

## Reporting bugs

Report bugs [here](https://github.com/nitodeco/gdshine/issues/new?template=bug_report.yml). Please follow the instructions in the template when you do.

Notably, please include a minimal reproduction: the smallest shader that shows the problem, the gdshine command you ran and its output, and your gdshine configuration if you have one. A few lines of shader code are almost always enough; please don't attach a whole Godot project.

Make sure that the bug you are experiencing is reproducible in the latest gdshine release, or on the `main` branch if you build from source.

If you run into a bug which wasn't present in an earlier gdshine version (what we call a _regression_), please mention it and clarify which versions you tested (both the one(s) working and the one(s) exhibiting the bug).

If gdshine disagrees with Godot about a shader (it reports an error Godot accepts, or accepts a shader Godot rejects), please say which Godot version you compared against.

## Proposing features or improvements

New lint rules, formatting options and other improvements are proposed with the [feature request template](https://github.com/nitodeco/gdshine/issues/new?template=feature_request.yml). For a new lint rule, include an example of code it should flag and code it should leave alone.

## Contributing pull requests

If you want to add new features, please make sure that:

- This functionality is desired, which means that it solves a common use case that several users will need when writing Godot shaders.
- You talked to other developers on how to implement it best. See also [Proposing features or improvements](#proposing-features-or-improvements).
- Even if it doesn't get merged, your PR is useful for future work by another developer.

Similar rules can be applied when contributing bug fixes - it's always best to discuss the implementation in the bug report first if you are not 100% sure about what would be the best fix.

### Check your changes

Every pull request must pass the same checks that run in CI:

```bash
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo build --locked
```

The Rust toolchain is pinned in `rust-toolchain.toml`, so `rustup` installs the right version automatically. Code is formatted with `cargo fmt`, which uses tabs and a line length of 120, like Godot's own code style.

### Be mindful of your commits

Try to make simple PRs that handle one specific topic. Just like for reporting issues, it's better to open 3 different PRs that each address a different issue than one big PR with three commits. This makes it easier to review, approve, and merge the changes independently.

When updating your fork with upstream changes, please use `git pull --rebase` to avoid creating "merge commits". Those commits unnecessarily pollute the git history when coming from PRs.

Also try to make commits that bring the project from one stable state to another stable state, i.e. if your first commit has a bug that you fixed in the second commit, try to merge them together before making your pull request. This includes fixing build issues or typos, adding documentation, etc.

### Format your commit messages with readability in mind

The way you format your commit messages is quite important to ensure that the commit history and changelog will be easy to read and understand. A Git commit message is formatted as a short title (first line) and an extended description (everything after the first line and an empty separation line).

The short title is the most important part, as it is what will appear in the changelog or in the GitHub interface unless you click the "expand" button. Try to keep that first line under 72 characters, but you can go slightly above if necessary to keep the sentence clear.

It should be written in English, starting with a capital letter, and usually with a verb in imperative form. A typical bugfix would start with "Fix", while the addition of a new feature would start with "Add". Don't add a prefix such as an area, a type or an issue number. Some examples:

- Add a lint rule for division by a possibly zero value
- Keep comments attached to the uniform they describe when formatting
- Fix the parser rejecting hints on uniform arrays

If your commit fixes a reported issue, please include it in the _description_ of the PR (not in the title, or the commit message) using one of the [GitHub closing keywords](https://docs.github.com/en/issues/tracking-your-work-with-issues/linking-a-pull-request-to-an-issue) such as "Fixes #1234". This will cause the issue to be closed automatically if the PR is merged.

Here's an example of a well-formatted commit message (note how the extended description is also manually wrapped at 80 chars for readability):

```text
Flag smoothstep calls whose edges can be equal

smoothstep(edge0, edge1, x) is undefined when edge0 equals edge1, and GPUs
return NaN for it. The new rule flags calls where both edges come from the
same uniform or constant, which is the most common way this happens.
```

**Note:** When using the GitHub online editor or its drag-and-drop feature, *please* edit the commit title to something meaningful. Commits named "Update main.rs" won't be accepted.

### Document your changes

If your pull request adds a lint rule, a formatting option, a command or a configuration setting, you **must** document it, including an example where it helps. This is to ensure the documentation coverage doesn't decrease as contributions are merged.

If your pull request modifies parts of the code in a non-obvious way, make sure to add comments in the code as well. This helps other people understand the change without having to dive into the Git history.

### Write unit tests

When fixing a bug or contributing a new feature, we recommend including tests in the same commit as the rest of the pull request. Tests compare the output to a predetermined *expected result* to detect regressions.

Pull requests that include tests are more likely to be merged, since we can have greater confidence in them not being the target of regressions in the future.

For bugs, the tests should cover the functionality that was previously broken. If done well, this ensures regressions won't appear in the future again. For new features, the tests should cover the newly added functionality, testing both the "success" and "expected failure" cases if applicable. For a lint rule, that means shaders it must flag and shaders it must not flag.

Feel free to contribute standalone pull requests to add new tests or improve existing tests as well.

### Test against Godot and random input

Compile checks must agree with Godot. [`scripts/compare_with_godot.py`](scripts/compare_with_godot.py) compiles shaders with a Godot binary and lists the shaders where gdshine and Godot disagree, and [`scripts/mutate_shaders.py`](scripts/mutate_shaders.py) makes broken copies of shaders to compare on:

```bash
scripts/mutate_shaders.py /tmp/mutants path/to/godot/project
scripts/compare_with_godot.py --godot path/to/godot --verbose path/to/godot/project /tmp/mutants
```

`cargo test` also runs a fuzz test that feeds randomly changed shaders through the parser, linter and formatter. Run it longer with other inputs when you change any of them:

```bash
GDSHINE_FUZZ_ROUNDS=4000 GDSHINE_FUZZ_SEED=7 cargo test --release -p gdshine fuzz
```

## Communicating with developers

To communicate with developers (e.g. to discuss a feature you want to implement or a bug you want to fix), use the [issue tracker](https://github.com/nitodeco/gdshine/issues). If there is an existing issue about a topic you want to discuss, you can participate directly. If not, you can open a new issue. Please mind the guidelines outlined above for bug reporting.

Everyone taking part is expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

Thanks for your interest in contributing!
