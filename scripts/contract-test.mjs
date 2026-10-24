import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { checkIllustrationContracts } from "./illustration-contract-test.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const schema = JSON.parse(
  await readFile(path.join(root, "contracts", "runtime.schema.json"), "utf8"),
);
const runtime = await readFile(
  path.join(root, "packages", "contracts", "src", "runtime.ts"),
  "utf8",
);

const requiredHealthFields = schema.definitions.HealthResponse.required;
const requiredRuntimeFields = schema.definitions.RuntimeResponse.required;
for (const field of [...requiredHealthFields, ...requiredRuntimeFields]) {
  if (!runtime.includes(field)) {
    throw new Error(`Generated DTO omits required field: ${field}`);
  }
}
if (!runtime.includes('"native" | "web"')) {
  throw new Error("Generated DTO omits the host discriminator");
}

await checkIllustrationContracts(root);
