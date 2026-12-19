import { accessSync, chmodSync, constants, existsSync } from "node:fs";
import { join } from "node:path";
import { type ExtensionContext, commands, window, workspace } from "vscode";
import { LanguageClient, type LanguageClientOptions, type ServerOptions } from "vscode-languageclient/node";

const IS_WINDOWS = process.platform === "win32";
const BINARY_NAME = IS_WINDOWS ? "gdshine.exe" : "gdshine";
const EXECUTABLE_MODE = 0o755;

const isExecutable = (path: string): boolean => {
	try {
		accessSync(path, constants.X_OK);

		return true;
	} catch {
		return false;
	}
};

const clientHolder: { maybeClient: LanguageClient | undefined } = { maybeClient: undefined };

const getBinaryPath = (context: ExtensionContext): string => {
	const configuredPath = workspace.getConfiguration("gdshine").get<string>("path", "").trim();

	if (configuredPath !== "") {
		return configuredPath;
	}

	const bundledPath = join(context.extensionPath, "bin", BINARY_NAME);

	if (!existsSync(bundledPath)) {
		return BINARY_NAME;
	}

	if (!IS_WINDOWS && !isExecutable(bundledPath)) {
		chmodSync(bundledPath, EXECUTABLE_MODE);
	}

	return bundledPath;
};

const startClient = async (context: ExtensionContext): Promise<void> => {
	const binaryPath = getBinaryPath(context);
	const serverOptions: ServerOptions = {
		command: binaryPath,
		args: ["server"],
	};
	const clientOptions: LanguageClientOptions = {
		documentSelector: [
			{ scheme: "file", language: "gdshader" },
			{ scheme: "untitled", language: "gdshader" },
		],
	};
	const client = new LanguageClient("gdshine", "gdshine", serverOptions, clientOptions);
	clientHolder.maybeClient = client;

	try {
		await client.start();
	} catch (error) {
		clientHolder.maybeClient = undefined;
		const reason = error instanceof Error ? error.message : String(error);
		void window.showErrorMessage(
			`gdshine could not start the language server at "${binaryPath}": ${reason}. Install gdshine or set gdshine.path.`,
		);
	}
};

const stopClient = async (): Promise<void> => {
	const { maybeClient } = clientHolder;
	clientHolder.maybeClient = undefined;

	if (maybeClient !== undefined) {
		await maybeClient.stop();
	}
};

export const activate = async (context: ExtensionContext): Promise<void> => {
	context.subscriptions.push(
		commands.registerCommand("gdshine.restartServer", async () => {
			await stopClient();
			await startClient(context);
		}),
		workspace.onDidChangeConfiguration(async (event) => {
			if (event.affectsConfiguration("gdshine.path")) {
				await stopClient();
				await startClient(context);
			}
		}),
	);

	await startClient(context);
};

export const deactivate = (): Promise<void> => stopClient();
