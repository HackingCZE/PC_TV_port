// This runs in an isolated world in the PC TV browser. No form values leave the page.
(() => {
    if (!["https:", "http:", "file:"].includes(location.protocol) || globalThis.pcTvFocus) return;
    globalThis.pcTvFocus = true;
    // Signal a change of editor without sending the field's name or contents.
    for (const event of ["focusin", "focusout"]) {
        document.addEventListener(event, () => {
            if (document.visibilityState === "visible") globalThis.pcTvControls?.("field");
        }, true);
    }

    // A manual popover lives in Chrome's top layer. It cannot be clipped by a
    // poster's overflow container or hidden behind a sibling with a z-index.
    const ring = document.createElement('div');
    ring.popover = 'manual';
    ring.inert = true;
    ring.setAttribute('aria-hidden', 'true');
    ring.style.cssText = `
        all:initial !important; position:fixed !important; inset:auto !important;
        pointer-events:none !important; box-sizing:border-box !important;
        border:4px solid #ff922b !important; border-radius:10px !important;
        box-shadow:0 0 0 1.5px #171717, inset 0 0 0 1.5px #171717 !important;
        background:transparent !important; transition:none !important;
    `;
    // A favorite can switch the ring off for its site, as the default one for
    // YouTube's television interface does. That page marks its own selection.
    const quiet = (globalThis.pcTvRingOff || []).some(address => location.href.startsWith(address));
    let marked, anchor, pending, concealed = quiet;
    function focused() {
        let el = document.activeElement;
        while (el?.shadowRoot?.activeElement) el = el.shadowRoot.activeElement;
        return el === document.body || el === document.documentElement ? null : el;
    }

    // Inline links wrapping block cards can have only a zero-width line box.
    // Include the visible contents instead of outlining that line at the bottom.
    function bounds(el) {
        const base = el.getBoundingClientRect();
        if (base.width >= 12 && base.height >= 12 && getComputedStyle(el).display !== "inline") return base;
        const boxes = [base];
        for (const child of el.children) {
            if (child.checkVisibility({visibilityProperty:true,opacityProperty:true})) {
                boxes.push(child.getBoundingClientRect());
            }
        }
        const visible = boxes.filter(r => r.width > 1 && r.height > 1);
        if (!visible.length) return base;
        const x = Math.min(...visible.map(r=>r.left));
        const y = Math.min(...visible.map(r=>r.top));
        return new DOMRect(x, y, Math.max(...visible.map(r=>r.right))-x, Math.max(...visible.map(r=>r.bottom))-y);
    }

    function draw() {
        pending = 0;
        if (concealed || !marked?.isConnected || !document.hasFocus() || marked.matches('iframe,frame')) {
            ring.remove();
            return;
        }
        const r = bounds(marked);
        const w = document.documentElement.clientWidth;
        const h = innerHeight;
        if (r.width < 2 || r.height < 2 || r.bottom <= 0 || r.right <= 0 || r.top >= h || r.left >= w) {
            ring.remove();
            return;
        }
        const left = Math.max(2, Math.floor(r.left)-6);
        const top = Math.max(2, Math.floor(r.top)-6);
        const width = Math.min(w-2, Math.ceil(r.right)+6)-left;
        const height = Math.min(h-2, Math.ceil(r.bottom)+6)-top;
        for (const [prop, value] of Object.entries({left, top, width, height})) {
            ring.style.setProperty(prop, value+'px', 'important');
        }
        if (!ring.isConnected) document.documentElement.append(ring);
        if (!ring.matches(':popover-open')) ring.showPopover();
    }
    function schedule() {
        if (!pending) pending = requestAnimationFrame(draw);
    }
    // player.js hides the ring together with a fullscreen player's controls.
    globalThis.pcTvRing = hide => { concealed = hide || quiet; schedule(); };
    const resize = new ResizeObserver(schedule);
    function mark(el) {
        if (el !== marked) {
            resize.disconnect();
            marked = el;
            if (el) resize.observe(el);
        }
        schedule();
    }
    for (const name of ['scroll','resize','transitionend','animationend','fullscreenchange']) {
        window.addEventListener(name, schedule, true);
    }
    // Reposition when lazy-loaded content moves the selection without resizing it.
    new PerformanceObserver(schedule).observe({type:"layout-shift"});
    window.addEventListener('blur', schedule);
    window.addEventListener('focus', refresh);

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
            const r = bounds(el);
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
