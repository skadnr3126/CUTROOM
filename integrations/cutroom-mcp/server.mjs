import { readFile } from "node:fs/promises";
import { createConnection } from "node:net";
import { dirname, join } from "node:path";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";

const locator = join(process.env.LOCALAPPDATA, "com.namuk.tauri-app", "editor-control.json");
async function request(command) {
  let endpoint;
  try {
    endpoint = JSON.parse(await readFile(locator, "utf8"));
  } catch {
    throw new Error("연결 정보가 없습니다. 최신 컷룸 앱을 실행하세요.");
  }
  return new Promise((resolve, reject) => {
    const socket = createConnection({ host: "127.0.0.1", port: endpoint.port });
    socket.setEncoding("utf8");
    let response = "";
    const rendersVideo = command.action === "export_scene" ||
      (command.action === "cut_clip_range" && command.disposition === "library");
    const importsSharedMedia = ["import_shared_sources", "publish_shared_sources", "publish_shared_folder"].includes(command.action);
    socket.setTimeout(rendersVideo || importsSharedMedia ? 30 * 60_000 : 90_000,
      () => socket.destroy(new Error(importsSharedMedia || command.action === "organize_shared_library"
        ? "컷룸 응답 시간이 초과되었습니다. 공용 보관함을 조회해 반영 여부를 확인하세요."
        : "컷룸 응답 시간이 초과되었습니다. 타임라인을 조회해 반영 여부를 확인하세요.")));
    socket.on("error", reject);
    socket.on("connect", () => socket.write(JSON.stringify({ token: endpoint.token, command }) + "\n"));
    socket.on("data", chunk => { response += chunk; });
    socket.on("end", () => {
      try {
        const message = JSON.parse(response);
        if (message.error) throw new Error(message.error);
        resolve(message.result);
      } catch (error) { reject(error); }
    });
  });
}
const server = new McpServer({ name: "cutroom", version: "0.1.0" });
server.registerTool("workspace_guide", {
  description: "Read the editing workflow shipped with this Cutroom MCP server, including captions, media and portable projects.",
  inputSchema: {},
  annotations: { readOnlyHint: true }
}, async () => {
  const guide = await readFile(join(dirname(process.argv[1]), "WORKFLOW.md"), "utf8");
  return { content: [{ type: "text", text: guide }] };
});
const sceneId = z.string().uuid().describe("ID from timeline");
const expected = z.number().int().nonnegative().describe("Current scene revision");
const atMs = z.number().int().nonnegative().describe("Time in milliseconds from scene start");
const captionText = z.string().min(1).describe("The entire caption, with a newline character between display lines. All lines share this caption's timing.");
const cue = z.object({ startMs: z.number().int().nonnegative(), endMs: z.number().int().positive(), text: captionText });
function tool(action, description, inputSchema) {
  server.registerTool(action, { description, inputSchema }, async args => {
    try {
      const data = await request({ ...args, action });
      return { content: [{ type: "text", text: JSON.stringify(data) }] };
    } catch (error) {
      return { isError: true, content: [{ type: "text", text: String(error.message ?? error) }] };
    }
  });
}
tool("timeline", "List the open Cutroom project's scenes, durations, IDs, revisions and source-bin folders (id, name and parentId), including empty folders. For creative work read get_shared_guidelines for the user's current production direction.", {});
tool("get_shared_guidelines", "Read the user's shared production brief and its revision. For work such as writing scripts, designing captions, making media or creative editing, read this before making style choices.", {});
tool("set_shared_guidelines", "Save the full production brief shared by all Cutroom projects on this computer. Use when the user asks to change the shared brief. Read it first, keep unrelated text, and on conflict read the latest version before editing.", {
  expected: z.number().int().nonnegative().max(0xffffffff).describe("Revision from get_shared_guidelines"),
  text: z.string().describe("Complete updated brief including paragraph breaks. An empty string clears it.")
});
const markerProject = z.string().uuid().describe("Target project ID previously read from timeline");
const markerNumber = z.number().int().positive().max(0xffffffff).describe("Permanent edit point number within this project");
tool("list_edit_points", "List this project's numbered edit points, including those whose original target needs attention. Use for requests such as '편집점 1'.", {
  projectId: markerProject
});
tool("resolve_edit_point", "Locate a numbered edit point in the current edit without moving the playhead. Returns current scene-relative atMs, scene revision (expected), and clipId and clip-relative clipAtMs when applicable. Fails for an unavailable target.", {
  projectId: markerProject, number: markerNumber
});
tool("add_edit_point", "Create a numbered edit point at an explicit scene-relative time. To mark a specific visual placement, supply its clipId. Returns its assigned number. If the response is lost, list points to check before creating another.", {
  projectId: markerProject, sceneId, expected, atMs, clipId: z.string().uuid().optional()
});
tool("remove_edit_point", "Remove the specified numbered edit point from its project. Use the number from list_edit_points.", {
  projectId: markerProject, number: markerNumber
});
tool("apply_at_edit_point", "Edit the saved target of a numbered point. Resolve the number before writing and pass its expected scene revision. The target is checked again at commit. On a conflict resolve it again and review the intended edit before retrying. Does not use the shared playhead.", {
  projectId: markerProject, number: markerNumber, expected,
  edit: z.discriminatedUnion("type", [
    z.object({type: z.literal("addCaption"), text: captionText}).strict(),
    z.object({type: z.literal("insertVideo"), assetId: z.string().uuid()}).strict(),
    z.object({type: z.literal("splitClip")}).strict()
  ])
});
const bgmAnchor = z.object({sceneId, offsetMs:atMs.nullable().describe("0 = scene start, null = follow the scene end, or a scene-relative millisecond position")}).strict();
const bgmClip = z.object({
  id:z.string().uuid().describe("Stable BGM clip ID. Generate once for an addition and reuse when retrying."),
  assetId:z.string().uuid().describe("Audio asset from list_bgm"),
  start:bgmAnchor, end:bgmAnchor,
  volume:z.number().int().min(0).max(100),
  fadeInMs:z.number().int().nonnegative(), fadeOutMs:z.number().int().nonnegative(),
  sourceDurationMs:z.number().int().positive().optional()
    .describe("Full measured source duration in milliseconds. Keep the returned value when editing. Cutroom fills this from asset metadata for new or resized clips."),
  sourceRange:z.object({inMs:z.number().int().nonnegative(), outMs:z.number().int().positive()}).strict().nullable().optional()
    .describe("Use this excerpt of the original song (milliseconds). Its length limits the placement. Omit or use null for the whole song.")
}).strict();
const bgmProject = z.string().uuid().describe("Open project ID returned by list_bgm");
tool("list_bgm", "List music in the source bin and all timeline BGM clips with their editable settings. Use timeline for scene IDs.", {});
tool("set_bgm", "Add or update one timeline BGM. The maximum placement is one pass of the selected source excerpt or whole song, capped at timeline end. Use that length for new clips unless a shorter placement is requested. For more repetitions place additional clips. Use list_bgm and timeline for source duration and anchors. For new clips use a fresh UUID, volume 35 and zero fades unless requested. To update, copy the previous clip from list_bgm to expected and change only the desired fields in clip. Undoable.", {
  projectId:bgmProject, clip:bgmClip, expected:bgmClip.nullable().optional()
});
tool("delete_bgm", "Remove one timeline BGM clip, preserving its source music in the bin. Pass the clip previously read from list_bgm. Undoable.", {
  projectId:bgmProject, expected:bgmClip
});
tool("get_selection", "Read the active editor selection and timeline playhead, in milliseconds. For a selected shared-library item, sharedSourceId identifies the reusable source. sourceId refers to a project asset. volumeTarget identifies selected audio for clip volume tools.", {});
tool("get_asset", "Resolve an asset in the open project to its media path, duration and audio metadata.", {assetId:z.string().uuid()});
tool("scene", "Read a scene including its script (text), captions, source placements and current revision.", { sceneId });
tool("add_scene", "Append a scene to the open timeline. Omit text for an empty scene, or supply its script. Returns projectId, sceneId and revision for subsequent edits. Undoable. If the response is lost, inspect timeline before creating another scene.", {
  projectId: z.string().uuid().describe("Open project ID from timeline"),
  text: z.string().regex(/\S/, "Omit text for an empty scene.").optional().describe("Initial script for this scene, including paragraph breaks")
});
tool("set_scene_script", "Save the complete script for one scene. Read scene first and preserve any passages outside the requested edit. Undoable.", {
  sceneId, expected, text: z.string().describe("Full script including paragraph breaks. An empty string clears the script.")
});
const clipScope = {
  projectId: z.string().uuid().describe("Open project ID from timeline"),
  sceneId
};
const editClip = { ...clipScope, expected };
const clipId = z.string().uuid().describe("ID from scene.clips or scene.overlays. For a single scene.visual with no clips, use sceneId.");
const sharedFolder = z.string().uuid().nullable().describe("Folder ID from list_shared_sources, or null for the library root");
const sharedEntry = z.string().uuid().describe("Entry ID for one named library file at its specific location");
tool("list_shared_sources", "Browse the shared library. Returns folders and named source entries with full library paths. Omit filters to list everything. Use sharedSourceId for timeline placement and entryId to organize one location.", {
  folderPath: z.string().optional().describe("Case-insensitive folder path from the library root, e.g. /브랜드/인트로. Windows backslashes are also accepted. Default /"),
  recursive: z.boolean().optional().describe("Include descendant folders and files. Default true; false lists only immediate children"),
  query: z.string().optional().describe("Case-insensitive substring of the displayed file name"),
  kind: z.enum(["video", "image", "audio"]).optional()
});
tool("organize_shared_library", "Organize shared folders and file entries by stable IDs from list_shared_sources. Removing a folder moves its contents into its parent. Returns the updated shared inventory.", {
  edit: z.discriminatedUnion("type", [
    z.object({type: z.literal("createFolder"), id: z.string().uuid().describe("Fresh UUID for the new folder"), parentId: sharedFolder, name: z.string().min(1)}).strict(),
    z.object({type: z.literal("renameFolder"), id: z.string().uuid(), name: z.string().min(1)}).strict(),
    z.object({type: z.literal("moveFolder"), id: z.string().uuid(), parentId: sharedFolder}).strict(),
    z.object({type: z.literal("removeFolder"), id: z.string().uuid()}).strict(),
    z.object({type: z.literal("moveEntries"), entryIds: z.array(sharedEntry).min(1), folderId: sharedFolder}).strict(),
    z.object({type: z.literal("renameEntry"), id: sharedEntry, name: z.string().min(1)}).strict()
  ])
});
tool("import_shared_sources", "Import local media files or entire directory trees into the shared library for reuse by any project. Preserves the dropped folders and supported image, video and audio files. Returns the updated inventory.", {
  paths: z.array(z.string().min(1)).min(1).describe("Absolute local paths to files or directories"),
  destFolderId: sharedFolder.optional().describe("Destination shared folder ID; defaults to the library root")
});
tool("publish_shared_sources", "Publish selected source-bin files to the computer's shared library. List project sources first. Return the shared library inventory after publishing.", {
  projectId: z.string().uuid(), assetIds: z.array(z.string().uuid()).min(1),
  destFolderId: sharedFolder.optional().describe("Destination shared folder ID; defaults to the library root")
});
tool("publish_shared_folder", "Copy an open project's source-bin folder into the shared library, preserving the selected folder, its subfolders (including empty ones) and their media. Returns the updated shared inventory. Repeated publication merges matching paths.", {
  projectId: z.string().uuid().describe("Open project ID from timeline"),
  projectFolderId: z.string().uuid().describe("Source folder id from timeline.folders"),
  destFolderId: sharedFolder.optional()
});
tool("place_shared_source", "Place a shared video, image or audio directly on the open project's timeline. Read timeline and the target scene first. Returns the project assetId, scene revision and clipId. Dedicated scene audio returns clipId: null, while visuals and BGM return their saved clip ID.", {
  ...editClip, sharedSourceId: z.string().uuid().describe("Source ID returned by list_shared_sources"), atMs,
  clipId: z.string().uuid().describe("Generate a fresh placement UUID, reuse it if the outcome is uncertain and check the scene or list_bgm before retrying."),
  track: z.number().int().min(0).max(0xffffffff).optional().describe("Visuals: 0 or omitted for the main track; a positive number for an overlay. Omit for audio."),
  durationMs: z.number().int().positive().optional().describe("Optional placement duration in milliseconds. Image default is 3000 ms."),
  audioTarget: z.enum(["bgm","scene"]).optional().describe("Audio only: bgm (default) for a music clip at atMs, or scene for the dedicated audio track at 0 ms with no durationMs.")
});
const volumeTarget = z.discriminatedUnion("kind", [
  z.object({kind: z.literal("clip"), clipId}).strict(),
  z.object({kind: z.literal("sceneAudio")}).strict()
]).describe("Use clip for a placed video with source audio, or sceneAudio for the scene's dedicated audio placement.");
tool("get_clip_volume", "Read the saved volume (0–100%, default 100), mute switch, and current scene revision for one placement. overriddenBySceneAudio indicates that this video's sound is replaced by the scene's dedicated audio.", {
  ...clipScope, target: volumeTarget
});
tool("set_clip_volume", "Set one placement's volume in preview and MP4 export. Use get_clip_volume for the current revision and mute state. Changing volume preserves the mute switch and other uses of the same source. Undoable.", {
  ...editClip, target: volumeTarget,
  volume: z.number().int().min(0).max(100).describe("Percentage of source level. 0 = silent, 100 = original.")
});
tool("list_bin_sources", "List the open project's source cards and their asset IDs, kinds, folders and missing status.", {});
tool("remove_bin_sources", "Remove one or more source cards from the open project's source bin in one edit. Look up projectId and asset IDs with list_bin_sources. Files and existing timeline placements remain available to the project.", {
  projectId: z.string().uuid(), assetIds: z.array(z.string().uuid()).min(1)
});
tool("list_bin_videos", "List available source-bin videos in the open project with their IDs, folders and durations.", {});
tool("insert_video", "Insert a full bin video on the main visual track at a scene-relative time. Splits a clip at an interior insertion point and pushes overlapping clips forward until a gap absorbs the shift. Undoable as one edit.", {
  ...editClip, assetId: z.string().uuid().describe("Video ID from list_bin_videos, import_video or register_output"), atMs
});
const clipMs = z.number().int().nonnegative().describe("Milliseconds from the clip's timeline start, including trim.offsetMs if present");
tool("split_clip", "Split a video or image clip at one time and keep both parts on the timeline. No media file is created. Read scene before editing and again for the new clip IDs. Undoable.", {
  ...editClip, clipId, atMs: clipMs
});
tool("cut_clip_range", "Cut a clip-relative interval [startMs, endMs) from one video clip. Leave at least 100 ms on both sides, with both cut points inside the visible video. Choose library to save the cut footage as a new MP4, or discard to remove it from the timeline. For scene-relative deletions across clip edges, use delete_track_range. Undoable.", {
  ...editClip,
  range: z.object({ clipId, startMs: clipMs, endMs: clipMs }).strict(),
  disposition: z.enum(["discard", "library"]),
  folderId: z.string().uuid().optional().describe("Destination bin folder from timeline for library cuts. Omit to save at the bin root.")
});
tool("delete_track_range", "Delete a scene-relative interval [startMs, endMs) on one visual track, including across clip boundaries. Fully covered clips are removed. Each surviving piece must meet the clip minimum (normally 100 ms). Following clips touching the cut move together up to the next gap. Source files are preserved. Undoable as one edit. Read scene for track numbers and the current revision.", {
  ...editClip,
  track: z.number().int().min(0).max(0xffffffff).describe("0 = main visual track. For overlays use scene.overlays[].track, or its 1-based array index if track is absent."),
  startMs: atMs,
  endMs: z.number().int().positive().describe("Exclusive end in milliseconds from scene start, greater than startMs and at most the scene duration.")
});
tool("rename_scene", "Rename a timeline scene. Read its revision from timeline first. An empty name restores the default numbered label. Undoable.", {
  sceneId, expected, name: z.string().describe("New single-line scene name")
});
tool("move_scene", "Move a timeline scene immediately before or after another scene. Use the IDs from timeline. Undoable.", {
  sceneId, targetId: z.string().uuid().describe("ID of the reference scene"), after: z.boolean().describe("true for after, false for before")
});
tool("captions", "Set the final complete timed caption list through the editor's undoable save. Read the scene first and preserve other captions. Optionally show the edited time.", {
  sceneId, expected, cues: z.array(cue), atMs: atMs.optional()
});
tool("seek", "Show the scene and move the live editor playhead.", { sceneId, atMs });
tool("add_caption", "Insert one caption at the scene playhead time using the editor's undoable insertion and existing subtitle style. Send the full multiline text in one call.", { sceneId, expected, atMs, text: captionText });
tool("delete_caption", "Delete one timeline caption block by its exact scene-relative start and end times. ASS text lines grouped in this block are removed together. Undoable.", { sceneId, expected, startMs: atMs, endMs: z.number().int().positive() });
tool("import_ass", "Import an existing UTF-8 ASS subtitle file into the chosen scene, preserving styles, drawings and effects. When authoring the file, put each multiline caption in one Dialogue event with \\N between its display lines. Replaces the current subtitle track and is undoable.", { sceneId, expected, path: z.string().min(1) });
tool("register_output", "Register a finished local image, video or audio file in the intended Cutroom project. Get projectId and optional folderId from timeline before starting generation. Use one jobId per output and reuse it on retry. Write completed files at fresh paths under mediaDirectory; its subfolders are the source bin folders and are indexed automatically. Registering the same path binds the discovered asset to the job.", {
  projectId: z.string().uuid(), jobId: z.string().uuid(), path: z.string().min(1), title: z.string().min(1).optional(), folderId: z.string().uuid().optional()
});
tool("import_video", "Import a local MP4 into the live source bin.", { path: z.string().min(1) });
tool("replace_video", "Switch a single video to an imported equal-duration source, preserving timings and overlays.", { sceneId, expected, assetId: z.string().uuid() });
tool("export_scene", "Render this scene and its saved captions to a new local MP4. Existing output files are protected.", { sceneId, expected, path: z.string().min(1) });
server.connect(new StdioServerTransport()).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
