import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { mkdir, mkdtemp, rmdir, unlink, writeFile } from "node:fs/promises";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";

test("group skill requests cross the MCP boundary with their exact scope and revisions", async t => {
  // Never point mutation tests at the running editor.
  const root = await mkdtemp(join(tmpdir(), "cutroom-skills-"));
  const data = join(root, "com.namuk.tauri-app");
  const locator = join(data, "editor-control.json");
  const token = randomUUID();
  const received = [];
  const bridge = createServer(socket => {
    let bytes = "";
    socket.setEncoding("utf8");
    socket.on("data", chunk => {
      bytes += chunk;
      if (!bytes.endsWith("\n")) return;
      const request = JSON.parse(bytes);
      received.push(request);
      socket.end(JSON.stringify(request.command.expected === 7
        ? { error: "다른 곳에서 변경되었습니다." }
        : { result: request.command }));
    });
  });
  const client = new Client({ name: "cutroom-skills-check", version: "1" });
  t.after(async () => {
    await client.close();
    bridge.close();
    await unlink(locator);
    await rmdir(data);
    await rmdir(root);
  });
  await new Promise((resolve, reject) => bridge.once("error", reject).listen(0, "127.0.0.1", resolve));
  await mkdir(data);
  await writeFile(locator, JSON.stringify({ token, port: bridge.address().port }));
  await client.connect(new StdioClientTransport({
    command: process.execPath, args: [fileURLToPath(new URL("server.mjs", import.meta.url))],
    env: { LOCALAPPDATA: root }
  }));
  const call = (name, args) => client.callTool({ name, arguments: args });
  const groupId = randomUUID();
  const ref = { groupId, skillId: randomUUID() };
  const fields = { name: "브금", description: "배경 음악을 넣을 때", text: "  선곡\n전환 확인\n", enabled: false };
  const edit = { ...ref, expected: 4 };
  const cases = [
    ["list_skills", { groupId, includeDeleted: true }],
    ["get_skill", ref],
    ["get_skill", { ...ref, revision: 1 }],
    ["create_skill", { ...ref, ...fields }],
    ["update_skill", { ...edit, ...fields }],
    ["delete_skill", edit],
    ["restore_skill", { ...edit, revision: 1 }]
  ];
  for (const [name, args] of cases) {
    const result = await call(name, args);
    const command = { action: name, ...args };
    assert.deepEqual(received.at(-1), { token, command });
    assert.deepEqual(JSON.parse(result.content[0].text), command);
  }
  for (const [name, args] of [
    ...cases.map(([name, { groupId, ...rest }]) => [name, rest]),
    ["delete_skill", ref],
    ["update_skill", { ...edit, ...fields, text: "  \n" }],
    ["create_skill", { ...ref, ...fields, enabled: "false" }],
    ["get_skill", { ...ref, revision: 0 }],
    ["restore_skill", { ...edit, revision: 2 ** 32 }],
    ["restore_skill", { ...edit, revision: 2, projectId: randomUUID() }]
  ]) {
    assert.equal((await call(name, args)).isError, true, name);
  }
  assert.equal(received.length, cases.length, "invalid input reached the editor");
  const conflict = await call("update_skill", { ...edit, ...fields, expected: 7 });
  assert.equal(conflict.isError, true);
  assert.equal(conflict.content[0].text, "다른 곳에서 변경되었습니다.");
  assert.equal(received.length, cases.length + 1, "conflicting write was retried");
});
