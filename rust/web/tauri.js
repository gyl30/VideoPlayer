const { invoke } = window.__TAURI__.core;
const footer = document.querySelector("footer");
const editor = document.querySelector("#name");
const seek = document.querySelector("#seek");
const volume = document.querySelector("#volume");
const times = document.querySelectorAll("time");
const groups = document.querySelectorAll("nav div");
const send = input => invoke("input", { input });
seek.oninput = () => send({ Seek: seek.valueAsNumber });
volume.oninput = () => send({ Volume: volume.valueAsNumber });
attachCanvas(send, () => invoke("frame"));

async function updateToolbar(state) {
    const toolbar = await invoke("toolbar");
    toolbar.forEach((items, i) => {
        for (const item of items) {
            const action = item.control;
            let button = groups[i].querySelector(`[data-action="${action}"]`);
            if (!button) {
                button = document.createElement("button");
                button.dataset.action = action;
                button.onclick = () => invoke("command", { action });
                groups[i].insertBefore(button, i === 0 ? volume : null);
            }
            button.disabled = !item.enabled;
            button.title = item.title;
            button.setAttribute("aria-label", item.title);
            // SVG 仅来自编译进程序的仓库资源。
            if (item.svg) button.innerHTML = item.svg;
            else button.textContent = state.rate;
        }
    });
    volume.title = `音量 ${state.volume}%`;
}

let previous = {};
async function refresh() {
    try {
        const state = await invoke("state");
        footer.hidden = !state.controls;
        footer.dataset.menu = state.menu_open;
        if (editor.disabled === state.editing) editor.disabled = !state.editing;
        if (previous.theme !== state.theme)
            footer.style.cssText = await invoke("theme", { name: state.theme });
        if (previous.elapsed !== state.elapsed) times[0].textContent = state.elapsed;
        if (previous.duration !== state.duration) times[1].textContent = state.duration;
        if (["theme", "playing", "paused", "rate", "volume", "muted", "fullscreen", "video",
            "can_play", "can_seek", "can_previous", "can_next"].some(key => previous[key] !== state[key]))
            await updateToolbar(state);
        seek.disabled = !state.can_seek;
        if (!seek.matches(":active")) seek.value = state.progress;
        if (!volume.matches(":active")) volume.value = state.volume;
        for (const input of [seek, volume])
            input.style.setProperty("--fill", (100 * input.valueAsNumber / Number(input.max)) + "%");
        previous = state;
    } finally {
        setTimeout(refresh, 33);
    }
}
refresh();
