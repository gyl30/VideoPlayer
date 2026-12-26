function attachCanvas(send, read) {
    const canvas = document.querySelector("canvas");
    const seek = document.querySelector("#seek");
    const ctx = canvas.getContext("2d", { alpha: false });

    new ResizeObserver(() => {
        if (canvas.clientWidth && canvas.clientHeight)
            send({ Resize: [canvas.clientWidth, canvas.clientHeight] });
    }).observe(canvas);
    canvas.onclick = e => send({ Pointer: [e.offsetX / canvas.clientWidth, e.offsetY / canvas.clientHeight] });
    canvas.ondblclick = () => send("Fullscreen");
    canvas.oncontextmenu = e => { e.preventDefault(); send("Menu"); };
    canvas.onwheel = e => send({ Scroll: -e.deltaY });
    let lastMotion = -Infinity;
    let lastX, lastY;
    document.onmousemove = e => {
        if (e.clientX === lastX && e.clientY === lastY) return;
        lastX = e.clientX;
        lastY = e.clientY;
        if (performance.now() - lastMotion > 100) {
            lastMotion = performance.now();
            send("Motion");
        }
    };
    seek.onmousemove = e => send({ Hover: e.offsetX / seek.clientWidth });
    seek.onmouseleave = () => send("Leave");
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

    const footer = document.querySelector("footer");
    document.onkeydown = e => {
        if (e.isComposing || e.altKey || e.metaKey) return;
        if (footer.dataset.menu !== "true") {
            if (e.key === "Tab") return;
            if (e.target.closest("button") && ["Enter", " "].includes(e.key)) return;
            if (e.target.type === "range" && /^(Arrow|Home|End|Page)/.test(e.key)) return;
        }
        if (e.target === editor && !["Enter", "Escape", "Backspace"].includes(e.key)) return;
        e.preventDefault();
        const key = e.key === " " ? "Space" : e.key.replace(/^Arrow/, "");
        const name = e.ctrlKey ? "Ctrl+" + (e.shiftKey ? "Shift+" : "") + key.toUpperCase() : e.shiftKey && key === "Tab" ? "Shift+Tab" : key;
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
