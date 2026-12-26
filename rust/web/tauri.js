const { invoke } = window.__TAURI__.core;
const footer = document.querySelector("footer");
const editor = document.querySelector("#name");
const seek = document.querySelector("#seek");
const volume = document.querySelector("#volume");
const time = document.querySelector("time");
const toggle = document.querySelector("#toggle");
const rate = document.querySelector("#rate");
const fullscreen = document.querySelector("#fullscreen");

function command(action) { return invoke("command", { action }); }
for (const button of document.querySelectorAll("button"))
    button.onclick = () => command(button.dataset.action);
seek.oninput = () => command({ Seek: seek.valueAsNumber });
volume.oninput = () => command({ Volume: volume.valueAsNumber });

attachCanvas(input => invoke("input", { input }), () => invoke("frame"));
let theme;
async function refresh() {
    try {
        const state = await invoke("state");
        footer.hidden = !state.controls;
        if (editor.disabled === state.editing) editor.disabled = !state.editing;
        if (theme !== state.theme) {
            footer.style.cssText = await invoke("theme", { name: state.theme });
            theme = state.theme;
        }
        time.textContent = state.time;
        toggle.textContent = state.playing && !state.paused ? "暂停" : "播放";
        rate.textContent = state.rate;
        fullscreen.textContent = state.fullscreen ? "退出" : "全屏";
        if (!seek.matches(":active")) seek.value = state.progress;
        if (!volume.matches(":active")) volume.value = state.volume;
    } finally {
        setTimeout(refresh, 33);
    }
}
refresh();
