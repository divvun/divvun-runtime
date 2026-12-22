// The licences of the crates linked into a phone package's native library.

/** A crate, as `cargo tree` names it, and the licence its manifest gives. */
export interface Crate {
  name: string;
  licence: string;
}

/** The crates in what `cargo tree --prefix none --format '{p}|{l}'` prints, each once. */
export function cratesOf(tree: string): Crate[] {
  const lines = tree.split("\n").map((line) => line.replace(/ \(\*\)$/, "").trim());
  return [...new Set(lines)].filter(Boolean).sort().map((line) => {
    const at = line.lastIndexOf("|");
    return { name: line.slice(0, at), licence: line.slice(at + 1) };
  });
}

// [spec:drt:req:mobile.licences]
/**
 * Whether a crate under `licence`, an SPDX expression, can be used under
 * terms that are no GPL, LGPL or AGPL: of alternatives, one is enough. A
 * crate that gives no licence cannot. Cargo also takes `MIT/Apache-2.0`, an
 * older way to write alternatives.
 */
export function withoutGpl(licence: string): boolean {
  const tokens = licence.replaceAll("/", " OR ").match(/[()]|[^\s()]+/g) ?? [];
  const next = (token: string) => tokens[0] === token && tokens.shift() !== undefined;
  const alternatives = (): boolean => {
    let free = together();
    while (next("OR")) free = together() || free;
    return free;
  };
  const together = (): boolean => {
    let free = one();
    while (next("AND")) free = one() && free;
    return free;
  };
  const one = (): boolean => {
    if (next("(")) {
      const free = alternatives();
      if (!next(")")) throw new Error(`the licence ${licence} does not read`);
      return free;
    }
    const name = tokens.shift();
    if (next("WITH")) tokens.shift();
    return name !== undefined && !/^[AL]?GPL/i.test(name);
  };
  const free = alternatives();
  if (tokens.length > 0) throw new Error(`the licence ${licence} does not read`);
  return free;
}
