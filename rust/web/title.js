function attachTitle(send) {
    const header = document.querySelector("header");
    function paintIcon(canvas) {
        const bytes = Uint8ClampedArray.from(atob(canvas.dataset.rgba), c => c.charCodeAt(0));
        const size = Math.sqrt(bytes.length / 4);
        canvas.width = canvas.height = size;
        canvas.getContext("2d").putImageData(new ImageData(bytes, size, size), 0, 0);
    }
    const icons = new MutationObserver(changes => {
        for (const change of changes) paintIcon(change.target);
    });
    icons.observe(header, { subtree: true, attributes: true, attributeFilter: ["data-rgba"] });
    header.querySelectorAll("canvas[data-rgba]").forEach(paintIcon);
    const updateFocus = () => header.toggleAttribute("data-inactive", !document.hasFocus());
    window.addEventListener("focus", updateFocus);
    window.addEventListener("blur", updateFocus);
    updateFocus();
    const filename = header.querySelector(".filename");
    const measure = document.createElement("canvas").getContext("2d");
    const segmenter = Intl.Segmenter && new Intl.Segmenter(undefined, { granularity: "grapheme" });
    let timer, title, letters, start, width;
    function draw() {
        const rotated = letters.slice(start).concat(letters.slice(0, start));
        let low = 1, high = rotated.length;
        while (low < high) {
            const mid = Math.ceil((low + high) / 2);
            if (measure.measureText(rotated.slice(0, mid).join("")).width <= width) low = mid;
            else high = mid - 1;
        }
        filename.textContent = rotated.slice(0, low).join("");
    }
    function fitTitle() {
        const full = filename.title.trim() || (header.dataset.theme === "macos" ? "视频播放器" : "");
        if (title !== full) {
            title = full;
            filename.setAttribute("aria-label", title);
            letters = null;
            start = 0;
        }
        width = filename.clientWidth;
        measure.font = getComputedStyle(filename).font;
        const overflow = width > 0 && measure.measureText(title).width > width;
        filename.classList.toggle("scrolling", overflow);
        if (!overflow) {
            clearInterval(timer);
            timer = null;
            filename.textContent = title;
            return;
        }
        if (!letters) {
            const loop = title + "      ";
            letters = segmenter ? Array.from(segmenter.segment(loop), part => part.segment) : Array.from(loop);
        }
        draw();
        timer ??= setInterval(() => {
            start = (start + 1) % letters.length;
            draw();
        }, 320);
    }
    new ResizeObserver(fitTitle).observe(filename);
    const changes = new MutationObserver(fitTitle);
    changes.observe(filename, { attributes: true, attributeFilter: ["title"] });
    changes.observe(header, { attributes: true, attributeFilter: ["data-theme"] });
    const button = e => e.target.closest("[data-window]");
    let press;
    header.onpointerdown = e => {
        press = null;
        if (e.button !== 0 || button(e)) return;
        press = [e.clientX, e.clientY];
    };
    header.onpointermove = e => {
        if (press && (e.buttons & 1) && Math.hypot(e.clientX - press[0], e.clientY - press[1]) >= 3) {
            press = null;
            send("Drag");
        }
    };
    const release = () => { press = null; };
    window.addEventListener("pointerup", release, true);
    window.addEventListener("pointercancel", release, true);
    window.addEventListener("blur", release);
    header.ondblclick = e => {
        if (!button(e)) send("Maximize");
    };
    header.onclick = e => {
        const target = button(e);
        if (target) send(target.dataset.window);
    };
}
