// This runs in an isolated world in the PC TV browser. No form values leave the page.
(() => {
    if (!["https:", "http:", "file:"].includes(location.protocol) || globalThis.pcTvFocus) return;
    globalThis.pcTvFocus = true;

    const sheet = new CSSStyleSheet();
    sheet.replaceSync(`
        [data-pctv-focus] {
            outline: 4px solid #ff922b !important;
            outline-offset: 2px !important;
            box-shadow: 0 0 0 2px #151515, 0 0 0 7px #151515 !important;
        }
    `);
    let marked, anchor;
    function focused() {
        let el = document.activeElement;
        while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
        return el === document.body || el === document.documentElement ? null : el;
    }
    function mark(el) {
        if (el === marked) return;
        marked?.removeAttribute("data-pctv-focus");
        marked = el;
        if (!el) return;
        const root = el.getRootNode();
        if (!root.adoptedStyleSheets.includes(sheet)) root.adoptedStyleSheets.push(sheet);
        el.setAttribute("data-pctv-focus", "");
    }

    // Some lists keep keyboard focus on the input while moving a virtual cursor.
    const observer = new MutationObserver(refresh);
    function refresh() {
        observer.disconnect();
        const el = focused();
        if (!el) return mark(null);
        const root = el.getRootNode();
        observer.observe(el, { attributes:true, attributeFilter:["aria-expanded","aria-activedescendant","aria-controls","aria-owns"] });
        let option = root.getElementById(el.getAttribute("aria-activedescendant") || "");
        const list = root.getElementById(el.getAttribute("aria-controls") || el.getAttribute("aria-owns") || "");
        if (list && el.getAttribute("aria-expanded") !== "false") {
            observer.observe(list, { subtree:true, childList:true, attributes:true, attributeFilter:["aria-selected"] });
            option ??= list.querySelector('[role="option"][aria-selected="true"]');
        }
        mark(el.getAttribute("aria-expanded") !== "false" && option?.getClientRects().length ? option : el);
    }
    window.addEventListener("focusin", refresh, true);
    window.addEventListener("focusout", () => queueMicrotask(refresh), true);
    window.addEventListener("pointerdown", () => { anchor = null; refresh(); }, true);
    refresh();

    // Tab order can lead back into the search bar (clear, microphone, etc.).
    // Pick a visible control in the next row, aligned with the field if possible.
    function moveFrom(field, direction) {
        const rect = field.getBoundingClientRect();
        const cx = rect.left + rect.width / 2;
        let best, score = Infinity;
        for (const el of field.getRootNode().querySelectorAll(
            'a[href],button,input,textarea,select,[tabindex],[contenteditable="true"]'
        )) {
            if (el === field || el.tabIndex < 0 || el.matches(":disabled") ||
                el.closest('[inert],[hidden],[aria-hidden="true"],[role="listbox"]')) continue;
            const r = el.getBoundingClientRect();
            const gap = direction > 0 ? r.top - rect.bottom : rect.top - r.bottom;
            if (gap < -2 || !r.width || !r.height || r.right <= 0 || r.left >= innerWidth ||
                r.bottom <= 0 || r.top >= innerHeight || !el.checkVisibility({visibilityProperty:true,opacityProperty:true})) continue;
            const distance = gap + Math.max(0, r.left - cx, cx - r.right) * 0.4;
            if (distance < score) { best = el; score = distance; }
        }
        best?.focus();
        return best && focused() === best;
    }
    window.addEventListener("keydown", event => {
        if (!event.isTrusted || event.isComposing || event.key === "Shift") return;
        const previous = anchor;
        anchor = null;
        if (event.key === "Escape") {
            const field = focused();
            if (!field?.matches('[role="combobox"],[aria-autocomplete],input[type="search"],[role="search"] input,[role="search"] textarea')) return;
            anchor = field;
            // Let the site's own Escape handler dismiss suggestions before leaving the field.
            setTimeout(() => {
                if (field === anchor && focused() === field) field.blur();
                refresh();
            }, 0);
        } else if (previous?.isConnected && event.key === "Tab" && !event.ctrlKey && !event.altKey &&
                   (!focused() || focused() === previous) && moveFrom(previous, event.shiftKey ? -1 : 1)) {
            event.preventDefault();
            event.stopImmediatePropagation();
        }
    }, true);
})();
