import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { schemaType } from "./illustration-contract.mjs";
export async function writeListeningContract(root, check) {
  const schema = JSON.parse(await readFile(path.join(root, "contracts/listening.schema.json"), "utf8"));
  const source = "// @generated from contracts/listening.schema.json; do not edit.\n\n" + Object.entries(schema.$defs).map(([name, value]) => `export type ${name} = ${schemaType(value)};`).join("\n\n") + "\n";
  const file = path.join(root, "packages/contracts/src/listening.ts");
  if (check) {
    if (await readFile(file, "utf8") !== source) throw new Error("Generated listening contract is stale");
  } else await writeFile(file, source);
}
