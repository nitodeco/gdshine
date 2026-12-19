import { resolve } from "node:path";
import { runTests } from "@vscode/test-electron";

const extensionPath = resolve(import.meta.dirname, "..");

await runTests({
	version: "1.91.0",
	extensionDevelopmentPath: extensionPath,
	extensionTestsPath: resolve(extensionPath, "dist", "suite.js"),
	launchArgs: [resolve(extensionPath, "test", "__test__"), "--disable-extensions"],
});
