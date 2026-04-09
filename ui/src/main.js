// vcs-rs 前端入口 - Vanilla JS

import { invoke } from "@tauri-apps/api/core";
import { Channel } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { convertFileSrc } from "@tauri-apps/api/core";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

// ========== DOM 引用 ==========
const $ffmpegSection = document.getElementById("ffmpeg-section");
const $videoPath = document.getElementById("video-path");
const $btnSelectVideo = document.getElementById("btn-select-video");
const $videoInfo = document.getElementById("video-info");
const $btnGenerate = document.getElementById("btn-generate");
const $progressArea = document.getElementById("progress-area");
const $progressFill = document.getElementById("progress-fill");
const $progressText = document.getElementById("progress-text");
const $errorSection = document.getElementById("error-section");
const $errorMsg = document.getElementById("error-msg");
const $resultSection = document.getElementById("result-section");
const $resultFiles = document.getElementById("result-files");
const $btnOpenDir = document.getElementById("btn-open-dir");
const $optOutputLocation = document.getElementById("opt-output-location");
const $customDirRow = document.getElementById("custom-dir-row");
const $btnSelectCustomDir = document.getElementById("btn-select-custom-dir");
const $btnSelectFont = document.getElementById("btn-select-font");
const $btnToggleAdvanced = document.getElementById("btn-toggle-advanced");
const $advancedPanel = document.getElementById("advanced-panel");

// ========== 状态 ==========
let ffmpegPath = "";
let ffmpegOk = false;
let videoPath = "";
let videoInfoData = null;
let generating = false;
let resultFilesList = [];

// ========== 工具函数 ==========
function formatDuration(secs) {
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = Math.floor(secs % 60);
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

function showError(msg) {
  $errorMsg.textContent = msg;
  $errorSection.style.display = "";
}

function hideError() {
  $errorSection.style.display = "none";
}

function collectOptions() {
  return {
    output_location: $optOutputLocation.value,
    custom_output_directory: document.getElementById("opt-custom-dir").value,
    image_format: document.getElementById("opt-image-format").value,
    thumbnail_count: parseInt(document.getElementById("opt-thumbnail-count").value) || 9,
    filename_suffix: document.getElementById("opt-suffix").value,
    random_frame: document.getElementById("opt-random-frame").checked,
    keep_screenshots: document.getElementById("opt-keep-screenshots").checked,
    open_directory: document.getElementById("opt-open-directory").checked,
    max_thumbnail_width: 0,
    output_width: parseInt(document.getElementById("opt-output-width").value) || 1920,
    combine_screenshots: document.getElementById("opt-combine").checked,
    padding: parseInt(document.getElementById("opt-padding").value) || 10,
    spacing: parseInt(document.getElementById("opt-spacing").value) || 10,
    column_count: parseInt(document.getElementById("opt-column-count").value) || 3,
    add_video_info: document.getElementById("opt-add-info").checked,
    add_timestamp: document.getElementById("opt-add-timestamp").checked,
    draw_shadow: document.getElementById("opt-draw-shadow").checked,
    draw_border: document.getElementById("opt-draw-border").checked,
    font_path: document.getElementById("opt-font-path").value,
  };
}

function updateGenerateButton() {
  $btnGenerate.disabled = !ffmpegOk || !videoPath || generating;
  $btnGenerate.textContent = generating ? "生成中..." : "开始生成";
}

// ========== 检测 FFmpeg ==========
async function checkFfmpeg() {
  try {
    ffmpegPath = await invoke("check_ffmpeg");
    ffmpegOk = true;
    $ffmpegSection.innerHTML = `<div class="status ok">✓ 已检测到 FFmpeg: ${ffmpegPath}</div>`;
  } catch (e) {
    ffmpegOk = false;
    $ffmpegSection.innerHTML = `<div class="status error">✗ ${e}</div>`;
  }
  updateGenerateButton();
}

// ========== 加载视频文件（公用） ==========
async function loadVideo(path) {
  videoPath = path;
  $videoPath.value = videoPath;
  videoInfoData = null;
  resultFilesList = [];
  $resultSection.style.display = "none";
  hideError();

  try {
    videoInfoData = await invoke("get_video_info", { ffmpegPath, videoPath });
    const vi = videoInfoData;
    let html = `<span>时长: ${formatDuration(vi.duration_secs)}</span>`;
    html += `<span>分辨率: ${vi.width}x${vi.height}</span>`;
    html += `<span>帧率: ${vi.fps.toFixed(2)} fps</span>`;
    html += `<span>码率: ${vi.bitrate} kb/s</span>`;
    if (vi.video_codec) html += `<span>视频: ${vi.video_codec}</span>`;
    if (vi.audio_codec) html += `<span>音频: ${vi.audio_codec}</span>`;
    $videoInfo.innerHTML = html;
    $videoInfo.style.display = "";
  } catch (e) {
    showError("获取视频信息失败: " + e);
    $videoInfo.style.display = "none";
  }
  updateGenerateButton();
}

// ========== 选择视频文件 ==========
async function selectVideo() {
  const defaultDir = videoPath ? videoPath.replace(/[/\\][^/\\]*$/, "") : undefined;
  const selected = await openDialog({
    multiple: false,
    defaultPath: defaultDir,
    filters: [
      { name: "视频文件", extensions: ["mp4","mkv","avi","mov","wmv","flv","webm","m4v","mpg","mpeg","3gp","ts"] },
      { name: "所有文件", extensions: ["*"] },
    ],
  });
  if (!selected) return;
  await loadVideo(selected);
}

// ========== 开始生成 ==========
async function startGenerate() {
  if (!videoPath || !ffmpegOk || generating) return;

  generating = true;
  resultFilesList = [];
  $resultSection.style.display = "none";
  hideError();
  updateGenerateButton();

  $progressArea.style.display = "";
  $progressFill.style.width = "0%";
  $progressText.textContent = "准备中...";

  const options = collectOptions();

  const onProgress = new Channel();
  onProgress.onmessage = (msg) => {
    const pct = msg.total > 0 ? Math.round((msg.current / msg.total) * 100) : 0;
    $progressFill.style.width = pct + "%";
    $progressText.textContent = `${msg.status} (${msg.current}/${msg.total})`;
  };

  try {
    const result = await invoke("generate_thumbnails", {
      videoPath,
      options,
      ffmpegPath,
      onProgress,
    });

    resultFilesList = result.output_files;
    videoInfoData = result.video_info;

    $progressFill.style.width = "100%";
    $progressText.textContent = "生成完成！";

    // 显示结果
    $resultFiles.innerHTML = resultFilesList
      .map((f) => `<div class="result-file">${f}</div>`)
      .join("");
    $resultSection.style.display = "";
  } catch (e) {
    showError("生成失败: " + e);
  } finally {
    generating = false;
    updateGenerateButton();
  }
}

// ========== 打开所在目录 ==========
async function openOutputDir() {
  if (resultFilesList.length === 0) return;
  const dir = resultFilesList[0].replace(/[/\\][^/\\]*$/, "");
  try {
    await invoke("open_directory", { path: dir });
  } catch (e) {
    showError("打开目录失败: " + e);
  }
}

// ========== 选择自定义输出目录 ==========
async function selectCustomOutputDir() {
  const cur = document.getElementById("opt-custom-dir").value;
  const selected = await openDialog({
    directory: true,
    multiple: false,
    defaultPath: cur || (videoPath ? videoPath.replace(/[/\\][^/\\]*$/, "") : undefined),
  });
  if (selected) {
    document.getElementById("opt-custom-dir").value = selected;
  }
}

// ========== 选择自定义字体 ==========
async function selectFontFile() {
  const cur = document.getElementById("opt-font-path").value;
  const fontDefault = cur ? cur.replace(/[/\\][^/\\]*$/, "") : "C:\\Windows\\Fonts";
  const selected = await openDialog({
    multiple: false,
    defaultPath: fontDefault,
    filters: [
      { name: "字体文件", extensions: ["ttf","ttc","otf","woff","woff2"] },
      { name: "所有文件", extensions: ["*"] },
    ],
  });
  if (selected) {
    document.getElementById("opt-font-path").value = selected;
  }
}

// ========== 事件绑定 ==========
$btnSelectVideo.addEventListener("click", selectVideo);
$btnGenerate.addEventListener("click", startGenerate);
$btnOpenDir.addEventListener("click", openOutputDir);
$btnSelectCustomDir.addEventListener("click", selectCustomOutputDir);
$btnSelectFont.addEventListener("click", selectFontFile);

// 输出位置切换
$optOutputLocation.addEventListener("change", () => {
  $customDirRow.style.display = $optOutputLocation.value === "CustomFolder" ? "" : "none";
});

// 高级选项折叠
$btnToggleAdvanced.addEventListener("click", () => {
  const visible = $advancedPanel.style.display !== "none";
  $advancedPanel.style.display = visible ? "none" : "";
  $btnToggleAdvanced.textContent = visible ? "▸ 展开高级选项" : "▾ 收起高级选项";
});

// ========== 初始化 ==========
checkFfmpeg();

// 拖放文件支持
const appWindow = getCurrentWebviewWindow();
appWindow.onDragDropEvent((event) => {
  if (event.payload.type === "drop" && event.payload.paths.length > 0) {
    loadVideo(event.payload.paths[0]);
  }
});
