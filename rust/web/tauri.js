const { invoke } = window.__TAURI__.core;
const header = document.querySelector("header");
const filename = document.querySelector(".filename");
attachTitle(action => invoke("window_action", { action }));
const footer = document.querySelector("footer");
const canvas = document.querySelector("main > canvas");
const marks = document.querySelector(".track span");
const editor = document.querySelector("#name");
const seek = document.querySelector("#seek");
const volume = document.querySelector("#volume");
const times = document.querySelectorAll("time");
const groups = document.querySelectorAll("nav div");
const send = input => invoke("input", { input });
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
            if (item.pressed !== null) button.setAttribute("aria-pressed", item.pressed);
            button.setAttribute("aria-label", item.title);
            // SVG 仅来自编译进程序的仓库资源。
            if (item.svg) {
                button.style.setProperty("--icon-size", item.icon_size + "px");
                button.innerHTML = item.svg;
            }
            else button.textContent = state.rate;
        }
    });
    volume.title = `音量 ${state.volume}%`;
}

let previous = {};
async function refresh() {
    let delay = 50;
    try {
        const [state, maximized, interval] = await invoke("state");
        delay = interval;
        header.hidden = state.fullscreen;
        if (state.title !== previous.title)
            filename.title = state.title;
        if (state.theme !== previous.theme || previous.maximized !== maximized) {
            const spec = await invoke("chrome", { name: state.theme, maximized });
            header.parentElement.style.cssText = spec.frame;
            header.dataset.theme = state.theme;
            header.style.cssText = spec.style;
            const row = header.querySelector(".caption");
            row.querySelector(".app canvas").dataset.rgba = spec.app;
            for (const [index, item] of spec.buttons.entries()) {
                let button = row.querySelector(`[data-window="${item.action}"]`);
                if (!button) {
                    button = document.createElement("button");
                    button.dataset.window = item.action;
                    const icon = document.createElement("canvas");
                    icon.setAttribute("aria-hidden", "true");
                    button.append(icon);
                }
                const slot = row.children[index + 1];
                if (button !== slot) row.insertBefore(button, slot || null);
                button.title = item.label;
                button.setAttribute("aria-label", item.label);
                button.firstElementChild.dataset.rgba = item.icon;
            }
        }
        state.maximized = maximized;
        footer.hidden = !state.controls;
        canvas.dataset.cursor = state.cursor_visible;
        footer.dataset.boost = state.volume > 100;
        if (previous.volume !== state.volume) footer.querySelector(".percent").textContent = state.volume + "%";
        footer.dataset.menu = state.menu_open;
        footer.dataset.fullscreen = state.fullscreen;
        if (previous.accessible_text !== state.accessible_text)
            canvas.setAttribute("aria-label", state.accessible_text);
        if (previous.can_seek !== state.can_seek || JSON.stringify(previous.timeline) !== JSON.stringify(state.timeline))
            marks.style.background = await invoke("marks");
        if (editor.disabled === state.editing) editor.disabled = !state.editing;
        if (previous.theme !== state.theme)
            footer.style.cssText = await invoke("theme", { name: state.theme });
        if (previous.elapsed !== state.elapsed) times[0].textContent = state.elapsed;
        if (previous.duration !== state.duration) times[1].textContent = state.duration;
        if (["theme", "playing", "paused", "rate", "volume", "muted", "fullscreen", "video",
            "playlist_open", "can_play", "can_seek", "can_previous", "can_next"].some(key => previous[key] !== state[key]))
            await updateToolbar(state);
        seek.disabled = !state.can_seek;
        if (!seek.matches(":active")) seek.value = state.progress;
        seek.style.setProperty("--fill", (100 * seek.valueAsNumber) + "%");
        if (!volume.matches(":active")) {
            volume.value = state.volume;
            volume.style.setProperty("--level", state.volume + "%");
        }
        previous = state;
    } finally {
        setTimeout(refresh, delay);
    }
}
refresh();
