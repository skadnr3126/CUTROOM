import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";

const path = name => fileURLToPath(new URL(name, import.meta.url));
const source = process.argv.includes("--source");
const client = new Client({ name: "cutroom-guide-check", version: "1" });
try {
  await client.connect(new StdioClientTransport(source ? {
    command: process.execPath, args: [path("server.mjs")]
  } : {
    command: path("bundle/cutroom-node.exe"), args: [path("bundle/server.cjs")]
  }));
  const guide = await readFile(path("WORKFLOW.md"), "utf8");
  const entry = await readFile(path("../codex-workspace/AGENTS.md"), "utf8");
  const connector = await readFile(path("../codex-workspace/cutroom/SKILL.md"), "utf8");
  if (!source) {
    assert.equal(await readFile(path("bundle/AGENTS.md"), "utf8"), entry);
    assert.equal(await readFile(path("bundle/cutroom/SKILL.md"), "utf8"), connector);
  }
  const result = await client.callTool({ name: "workspace_guide", arguments: {} });
  assert.ok(!result.isError && result.content[0]?.type === "text");
  assert.equal(result.content[0].text, guide);
  const { tools } = await client.listTools();
  for (const name of ["list_skills", "get_skill", "create_skill", "update_skill", "delete_skill", "restore_skill"]) {
    const tool = tools.find(tool => tool.name === name);
    assert.ok(tool?.inputSchema.required.includes("groupId"), "Missing group-scoped tool: " + name);
    assert.ok(connector.includes("`" + name + "`"), "Missing connector instruction: " + name);
  }
  for (const { name } of tools) {
    assert.ok((guide + entry).includes("`" + name + "`"), "Document this MCP tool: " + name);
  }
  console.log("Verified workspace instructions and", tools.length, "documented MCP tools.");
} finally {
  await client.close();
}
