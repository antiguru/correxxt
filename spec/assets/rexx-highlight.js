// Highlights the specification's Rexx examples as correxxt reads them. The
// deploy builds correxxt's highlighter (`src/highlight`) for wasm32 and puts
// it at the book's root as `rexx-highlight.wasm`; each `rexx` block is handed
// to it, and its spans come back as highlight.js classes, so the theme colours
// them. Where the module is absent, as under `mdbook serve`, or a block fails
// in it, the block is left as it is.
(function () {
  "use strict";
  if (typeof path_to_root === "undefined" || typeof WebAssembly === "undefined") {
    return;
  }
  var blocks = document.querySelectorAll("code.language-rexx");
  if (blocks.length === 0) {
    return;
  }
  // The classes of `src/highlight/src/lib.rs`'s `Class`, in its numbering.
  var classes = [
    "hljs-keyword", // Keyword
    "hljs-variable", // Variable
    "hljs-number", // Constant
    "hljs-built_in", // Environment
    "hljs-string", // String
    "hljs-operator", // Operator
    "hljs-comment", // Comment
    "hljs-title", // Label
    "hljs-meta", // Directive
  ];
  var url = new URL("rexx-highlight.wasm", new URL(path_to_root || "./", window.location.href));

  function escape(text) {
    return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  // The offset in `text` of each UTF-8 byte offset, up to the text's end.
  function utf16Offsets(text) {
    var offsets = [];
    for (var i = 0; i < text.length; i++) {
      var code = text.codePointAt(i);
      var bytes = code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
      for (var b = 0; b < bytes; b++) {
        offsets.push(i);
      }
      if (code >= 0x10000) {
        i++;
      }
    }
    offsets.push(text.length);
    return offsets;
  }

  function highlight(exports, code) {
    var text = code.textContent;
    var bytes = new TextEncoder().encode(text);
    var at = exports.rexx_input(bytes.length);
    new Uint8Array(exports.memory.buffer, at, bytes.length).set(bytes);
    var count = exports.rexx_highlight();
    var spans = new Uint32Array(exports.memory.buffer, exports.rexx_spans(), count * 3);
    var offsets = utf16Offsets(text);
    var html = "";
    var last = 0;
    for (var i = 0; i < count; i++) {
      var start = offsets[spans[3 * i]];
      var end = offsets[spans[3 * i + 1]];
      var name = classes[spans[3 * i + 2]];
      if (start === undefined || end === undefined || start < last || !name) {
        continue;
      }
      html += escape(text.slice(last, start));
      html += '<span class="' + name + '">' + escape(text.slice(start, end)) + "</span>";
      last = end;
    }
    html += escape(text.slice(last));
    code.innerHTML = html;
    code.classList.add("hljs");
  }

  fetch(url)
    .then(function (response) {
      return response.ok ? response.arrayBuffer() : null;
    })
    .then(function (buffer) {
      return buffer ? WebAssembly.compile(buffer) : null;
    })
    .then(function (module) {
      if (!module) {
        return;
      }
      var instance = new WebAssembly.Instance(module, {});
      blocks.forEach(function (code) {
        try {
          highlight(instance.exports, code);
        } catch (error) {
          // A program nested past the module's stack traps; the block stays,
          // and the next one gets a fresh instance.
          instance = new WebAssembly.Instance(module, {});
        }
      });
    })
    .catch(function () {});
})();
