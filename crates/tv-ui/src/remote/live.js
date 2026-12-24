// This mirror only contains what this phone typed. Never request the TV's text.
let mirror = "", caret = 0, composing = false;
let writer = { revision: 0 };
function resetLive() {
  writer = { revision: 0 };
  mirror = "";
  caret = 0;
  composing = false;
  if (live) typing.value = "";
}

function sendEdit(before, erase, insert, after) {
  const session = writer;
  // The byte limit also applies to the Windows relay. Leave space for the
  // JSON envelope, integer offsets and the optional takeover confirmation.
  const encoder = new TextEncoder();
  const parts = [""];
  let bytes = 0;
  for (const c of insert) {
    const n = encoder.encode(JSON.stringify(c)).length - 2;
    if (bytes + n > 360) {
      parts.push("");
      bytes = 0;
    }
    parts[parts.length - 1] += c;
    bytes += n;
  }
  pending = pending.then(async () => {
    if ($("remote").hidden || session.failed) return;
    for (let i = 0; i < parts.length; i++) {
      const revision = await post("/live", JSON.stringify({
        before: i ? 0 : before, erase: i ? 0 : erase, insert: parts[i],
        after: i === parts.length - 1 ? after : 0, revision: session.revision
      }));
      if (!revision) {
        session.failed = true;
        if (writer === session) resetLive();
        return;
      }
      if (session.revision && revision !== session.revision) {
        // A new TV field or a confirmed takeover invalidates the old mirror.
        session.failed = true;
        if (writer === session) resetLive();
        return;
      }
      session.revision = revision;
    }
  });
  return pending;
}

function syncLive() {
  if (!live || composing) return;
  // DOM offsets count UTF-16 code units. The TV cursor counts code points.
  const next = typing.value;
  const end = typing.selectionDirection === "backward" ? typing.selectionStart : typing.selectionEnd;
  const pos = Array.from(next.slice(0, end)).length;
  if (mirror === next) {
    if (pos !== caret) sendEdit(pos - caret, 0, "", 0);
  } else {
    const a = Array.from(mirror), b = Array.from(next);
    let start = 0, oldEnd = a.length, newEnd = b.length;
    while (start < oldEnd && start < newEnd && a[start] === b[start]) start++;
    while (oldEnd > start && newEnd > start && a[oldEnd-1] === b[newEnd-1]) {
      oldEnd--;
      newEnd--;
    }
    sendEdit(oldEnd - caret, oldEnd - start, b.slice(start, newEnd).join(""), pos - newEnd);
  }
  mirror = next;
  caret = pos;
}

function backspace() {
  const {selectionStart: start, selectionEnd: end} = typing;
  if (!end) return sendEdit(0, 1, "", 0);
  const previous = Array.from(typing.value.slice(0, start)).pop();
  typing.setRangeText("", start === end ? start - previous.length : start, end, "end");
  syncLive();
  typing.focus();
}

typing.onbeforeinput = event => {
  if (!live || event.isComposing || composing) return;
  if (event.inputType === "deleteContentBackward" && !typing.selectionEnd) {
    event.preventDefault();
    backspace();
  } else if (event.inputType === "insertLineBreak" || event.inputType === "insertParagraph") {
    event.preventDefault();
    resetLive();
    command("/key/ok", undefined, newTap());
  }
};
typing.oninput = event => {
  if (!live) draft = typing.value;
  else if (!event.isComposing) syncLive();
};
typing.oncompositionstart = () => { composing = true; };
typing.oncompositionend = () => { composing = false; queueMicrotask(syncLive); };
typing.onselectionchange = syncLive;
document.addEventListener("selectionchange", () => {
  if (document.activeElement === typing) syncLive();
});
