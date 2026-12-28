// A program in a page's address, as in `playground.html#program=say%20%22hi%22`. The part of an
// address after `#` stays in the browser.

const PROGRAM = "#program=";

/** The playground's address for `program`. `page` is the address of a page beside it. */
export function linkTo(program, page) {
  // Beyond what `encodeURIComponent` does, since chats and Markdown end a link at some of these.
  const escaped = encodeURIComponent(program).replace(/[!'()*~]/g,
    (character) => `%${character.charCodeAt(0).toString(16).toUpperCase()}`);
  return new URL(`playground.html${PROGRAM}${escaped}`, page).href;
}

/** The program in the address part `hash`, or null where it has none. Fails for a broken one. */
export function programIn(hash) {
  return hash.startsWith(PROGRAM) ? decodeURIComponent(hash.slice(PROGRAM.length)) : null;
}
