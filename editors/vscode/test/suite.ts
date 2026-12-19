import { strict as assert } from "node:assert";
import { join } from "node:path";
import {
	type Diagnostic,
	DiagnosticSeverity,
	type TextEdit,
	type Uri,
	commands,
	languages,
	WorkspaceEdit,
	window,
	workspace,
} from "vscode";

const DIAGNOSTICS_TIMEOUT_IN_MS = 20_000;
const POLL_INTERVAL_IN_MS = 100;

const sleep = (durationInMs: number): Promise<void> =>
	new Promise((resolvePromise) => setTimeout(resolvePromise, durationInMs));

const waitForDiagnostics = async (uri: Uri, startedAtInMs: number): Promise<Diagnostic[]> => {
	const diagnostics = languages.getDiagnostics(uri);

	if (diagnostics.length > 0) {
		return diagnostics;
	}

	if (Date.now() - startedAtInMs > DIAGNOSTICS_TIMEOUT_IN_MS) {
		throw new Error("no diagnostics from gdshine");
	}

	await sleep(POLL_INTERVAL_IN_MS);

	return waitForDiagnostics(uri, startedAtInMs);
};

export const run = async (): Promise<void> => {
	const [folder] = workspace.workspaceFolders ?? [];
	assert.ok(folder, "the test workspace is open");

	const document = await workspace.openTextDocument(join(folder.uri.fsPath, "broken.gdshader"));
	await window.showTextDocument(document);
	assert.equal(document.languageId, "gdshader");

	const diagnostics = await waitForDiagnostics(document.uri, Date.now());
	const summaries = diagnostics.map((diagnostic) => ({
		code: diagnostic.code,
		severity: diagnostic.severity,
		line: diagnostic.range.start.line,
	}));
	assert.deepEqual(summaries, [
		{ code: "unused-variable", severity: DiagnosticSeverity.Warning, line: 3 },
		{ code: "undefined-name", severity: DiagnosticSeverity.Error, line: 4 },
	]);

	const edits = await commands.executeCommand<TextEdit[]>("vscode.executeFormatDocumentProvider", document.uri, {
		tabSize: 4,
		insertSpaces: false,
	});
	const workspaceEdit = new WorkspaceEdit();
	workspaceEdit.set(document.uri, edits ?? []);
	await workspace.applyEdit(workspaceEdit);
	assert.ok(document.getText().includes("void fragment() {\n"), "the document is formatted");
};
