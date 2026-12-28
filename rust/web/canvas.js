function attachCanvas(send, read) {
    const canvas = document.querySelector("main > canvas");
    const seek = document.querySelector("#seek");
    const volume = document.querySelector("#volume");
    const ctx = canvas.getContext("2d", { alpha: false });

    new ResizeObserver(() => {
        if (canvas.clientWidth && canvas.clientHeight)
            send({ Resize: [canvas.clientWidth, canvas.clientHeight] });
    }).observe(canvas);
    const position = e => [e.offsetX / canvas.clientWidth, e.offsetY / canvas.clientHeight];
    const surface = (event, e) => send({ Surface: [event, ...position(e)] });
    canvas.onpointerdown = e => {
        if (e.button !== 0) return;
        canvas.setPointerCapture(e.pointerId);
        if (e.ctrlKey || e.shiftKey) surface(e.ctrlKey ? "Toggle" : "Range", e);
        else surface("Down", e);
    };
    canvas.onpointerup = e => { if (e.button === 0) surface("Up", e); };
    canvas.onpointermove = e => surface("Move", e);
    canvas.onpointercancel = e => surface("Leave", e);
    canvas.onpointerleave = e => {
        // WebKit 释放指针捕获时，鼠标仍在画布内也会发送 pointerleave。
        if (e.pointerType === "mouse" && document.elementFromPoint(e.clientX, e.clientY) === canvas) return;
        surface("Leave", e);
    };
    canvas.onclick = e => {
        if (e.detail < 2 && !e.ctrlKey && !e.shiftKey) send({ Pointer: position(e) });
    };
    canvas.ondblclick = e => { if (!e.ctrlKey && !e.shiftKey) surface("Double", e); };
    canvas.oncontextmenu = e => { e.preventDefault(); surface("Context", e); };
    canvas.onwheel = e => send({ Scroll: -e.deltaY });

    const footer = document.querySelector("footer");
    footer.onpointerenter = () => send({ ControlsHover: true });
    footer.onpointerleave = () => send({ ControlsHover: false });
    footer.onfocusin = e => send({ ControlsFocus: e.target.matches(":focus-visible") });
    footer.onfocusout = () => send({ ControlsFocus: false });
    // 原生 range 保留 150 的读屏范围，指针只覆盖滑块两端圆心之间的 0 至 100。
    const setVolume = e => {
        const fraction = (e.offsetX - 5) / (volume.clientWidth - 10);
        const value = Math.round(Math.min(1, Math.max(0, fraction)) * 100);
        volume.valueAsNumber = value;
        volume.style.setProperty("--level", value + "%");
        send({ Volume: value });
    };
    volume.onpointerdown = e => {
        if (e.button !== 0 || !e.isPrimary) return;
        e.preventDefault();
        volume.setPointerCapture(e.pointerId);
        setVolume(e);
    };
    volume.onpointermove = e => {
        if (volume.hasPointerCapture(e.pointerId)) setVolume(e);
    };
    volume.oninput = () => send({ Volume: volume.valueAsNumber });
    volume.onwheel = e => {
        e.preventDefault();
        if (e.deltaY) send({ VolumeStep: -e.deltaY });
    };
    // WebKit 捕获指针后不会继续更新 range 的原生拖动值，统一按轨道坐标预览。
    let drag = null;
    const fraction = e => Math.min(1, Math.max(0, e.offsetX / seek.clientWidth));
    const scrub = e => {
        const value = fraction(e);
        seek.valueAsNumber = value;
        seek.style.setProperty("--fill", (value * 100) + "%");
        send({ Scrub: value });
    };
    seek.onpointerdown = e => {
        if (e.button !== 0 || seek.disabled || drag !== null) return;
        e.preventDefault();
        drag = e.pointerId;
        seek.setPointerCapture(drag);
        scrub(e);
    };
    seek.oninput = () => { if (drag === null) send({ Seek: seek.valueAsNumber }); };
    seek.onpointermove = e => {
        if (drag === e.pointerId) scrub(e);
        else if (drag === null) send({ Hover: fraction(e) });
    };
    seek.onpointerup = e => {
        if (drag !== e.pointerId || e.button !== 0) return;
        scrub(e);
        drag = null;
        send("CommitSeek");
    };
    seek.onpointercancel = seek.onlostpointercapture = e => {
        if (drag !== e.pointerId) return;
        drag = null;
        send("CancelSeek");
    };
    seek.onpointerleave = () => send("Leave");
    window.addEventListener("blur", () => {
        drag = null;
        send("CancelSeek");
        send("Leave");
        send({ Surface: ["Leave", 0, 0] });
        send({ ControlsHover: false });
        send({ ControlsFocus: false });
    });
    // 原生输入框接收输入法候选和粘贴，名称由画面上的列表对话框显示。
    const editor = document.querySelector("#name");
    const commit = () => {
        if (editor.value) send({ Key: ["", editor.value] });
        editor.value = "";
    };
    editor.oninput = e => { if (!e.isComposing) commit(); };
    editor.oncompositionend = commit;
    new MutationObserver(() => {
        if (editor.disabled) editor.blur();
        else editor.focus({ preventScroll: true });
    }).observe(editor, { attributes: true, attributeFilter: ["disabled"] });

    document.onkeydown = e => {
        if (e.isComposing || e.altKey || e.metaKey) return;
        // GTK 的反向 Tab 在 WebKit 中可能只有 code 能识别为 Tab。
        const tab = e.key === "Tab" || e.code === "Tab" || e.key === "ISO_Left_Tab";
        if (footer.dataset.menu !== "true") {
            if (tab) {
                if (e.ctrlKey) return;
                // WebKit 到达首尾后会把焦点移出页面，窗口内的按钮应能双向循环。
                const controls = [...document.querySelectorAll("button:enabled,input:enabled")]
                    .filter(node => node !== editor && node.getClientRects().length);
                const first = controls[0], last = controls.at(-1);
                if (first && (e.shiftKey ? e.target === first || e.target === document.body : e.target === last)) {
                    e.preventDefault();
                    (e.shiftKey ? last : first).focus();
                }
                return;
            }
            if (e.target.closest("button") && ["Enter", " "].includes(e.key)) return;
            if (e.target === volume && /^(Arrow|Page)/.test(e.key)) {
                e.preventDefault();
                send({ VolumeStep: ["ArrowUp", "ArrowRight", "PageUp"].includes(e.key) ? 1 : -1 });
                return;
            }
            if (e.target.type === "range" && /^(Arrow|Home|End|Page)/.test(e.key)) return;
        }
        if (e.target === editor && !["Enter", "Escape", "Backspace"].includes(e.key)) return;
        e.preventDefault();
        const key = tab ? "Tab" : e.key === " " ? "Space" : e.key === "ContextMenu" ? "Menu" : e.key.replace(/^Arrow/, "");
        const shift = e.shiftKey && key !== "?";
        const name = (e.ctrlKey ? "Ctrl+" : "") + (shift ? "Shift+" : "") + (e.ctrlKey ? key.toUpperCase() : key);
        send({ Key: [name, !e.ctrlKey && e.key.length === 1 ? e.key : ""] });
    };

    async function draw() {
        try {
            const frame = await read();
            if (frame.byteLength < 8) return;
            const size = new DataView(frame, frame.byteLength - 8);
            const width = size.getUint32(0, true);
            const height = size.getUint32(4, true);
            if (canvas.width !== width) canvas.width = width;
            if (canvas.height !== height) canvas.height = height;
            const rgba = new Uint8ClampedArray(frame, 0, frame.byteLength - 8);
            ctx.putImageData(new ImageData(rgba, width, height), 0, 0);
        } finally {
            requestAnimationFrame(draw);
        }
    }
    requestAnimationFrame(draw);
}
