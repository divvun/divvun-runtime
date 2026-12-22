// The licences of the crates linked into a phone package's native library, as
// Cargo gives them and as their files hold them.

/** A crate, as `cargo tree` names it, and the licence and address its manifest gives. */
export interface Crate {
  name: string;
  licence: string;
  repository: string;
}

/** The crates in what `cargo tree --prefix none --format '{p}|{l}|{r}'` prints, each once. */
export function cratesOf(tree: string): Crate[] {
  const lines = tree.split("\n").map((line) => line.replace(/ \(\*\)$/, "").trim());
  return [...new Set(lines)].filter(Boolean).sort().map((line) => {
    const [name, licence, repository] = line.split("|");
    return { name, licence, repository };
  });
}

/** An SPDX expression: one licence, a choice between several, or several at once. */
export type Expression = string | { any: Expression[] } | { all: Expression[] };

/**
 * Reads an SPDX expression. Cargo also takes `MIT/Apache-2.0`, an older way
 * to write a choice. An empty one, of a crate that gives no licence, is a
 * choice of none.
 */
export function parsed(licence: string): Expression {
  const tokens = licence.replaceAll("/", " OR ").match(/[()]|[^\s()]+/g) ?? [];
  const next = (token: string) => tokens[0] === token && tokens.shift() !== undefined;
  const unread = () => new Error(`the licence ${licence} does not read`);
  const joined = (word: string, term: () => Expression): Expression[] => {
    const terms = [term()];
    while (next(word)) terms.push(term());
    return terms;
  };
  const any = (): Expression => {
    const terms = joined("OR", all);
    return terms.length === 1 ? terms[0] : { any: terms };
  };
  const all = (): Expression => {
    const terms = joined("AND", one);
    return terms.length === 1 ? terms[0] : { all: terms };
  };
  const one = (): Expression => {
    if (next("(")) {
      const inner = any();
      if (!next(")")) throw unread();
      return inner;
    }
    const name = tokens.shift();
    if (name === undefined) throw unread();
    return next("WITH") ? `${name} WITH ${tokens.shift()}` : name;
  };
  if (tokens.length === 0) return { any: [] };
  const expression = any();
  if (tokens.length > 0) throw unread();
  return expression;
}

// [spec:drt:req:mobile.licences+1]
/**
 * The crates Divvun has a licence of its own to use, as if they were under
 * `MIT OR Apache-2.0`, whatever their manifests give: their names, by the
 * repository they come from. That licence is for CG-3 and HFST, and for no
 * other crate, so one that is not here is held to its manifest.
 */
const AGREED: Record<string, string[]> = {
  "https://github.com/divvun/cg3-rs": ["cg3"],
  "https://github.com/divvun/hfst-rs": ["hfst", "hfst-openfst"],
};

// [spec:drt:req:mobile.licences+1]
/** Whether Divvun has a licence of its own to use the crate `name` of `repository`. */
export function agreed(name: string, repository: string | null): boolean {
  return AGREED[repository ?? ""]?.includes(name) ?? false;
}

// [spec:drt:req:mobile.licences+1]
/**
 * Whether what is under `licence` can be used under terms that are no GPL,
 * LGPL or AGPL: of a choice, one is enough.
 */
export function withoutGpl(licence: string): boolean {
  const free = (expression: Expression): boolean => {
    if (typeof expression === "string") return !/^[AL]?GPL/i.test(expression);
    return "any" in expression ? expression.any.some(free) : expression.all.every(free);
  };
  return free(parsed(licence));
}

// [spec:drt:req:mobile.notices]
/**
 * The licences to take what is under `expression` by, of those `has` says
 * there is a text of: the MIT licence where it is offered, as its text is the
 * shortest, else the first that is no GPL. Undefined if a text is missing.
 */
export function chosen(expression: Expression, has: (id: string) => boolean): string[] | undefined {
  if (typeof expression === "string") return has(expression) ? [expression] : undefined;
  if ("all" in expression) {
    const each = expression.all.map((term) => chosen(term, has));
    return each.every((ids) => ids !== undefined) ? [...new Set(each.flat())] : undefined;
  }
  const offered = expression.any.map((term) => chosen(term, has)).filter((ids) => ids !== undefined);
  return offered.find((ids) => ids.join() === "MIT") ??
    offered.find((ids) => ids.every(withoutGpl)) ?? offered[0];
}

const PHRASES: [string, RegExp][] = [
  ["MIT", /obtaining a copy of this software and associated documentation files/i],
  ["BSD-3-Clause", /Redistributions of source code must retain.*endorse or promote products/i],
  ["BSD-2-Clause", /Redistributions of source code must retain(?!.*endorse or promote products)/i],
  ["Apache-2.0 WITH LLVM-exception", /TERMS AND CONDITIONS FOR USE, REPRODUCTION.*LLVM Exceptions/],
  ["Apache-2.0", /Version 2\.0, January 2004.*TERMS AND CONDITIONS FOR USE, REPRODUCTION/],
  ["Unicode-3.0", /UNICODE LICENSE V3/],
  ["Unlicense", /This is free and unencumbered software/],
  ["Zlib", /This software is provided 'as-is', without any express or implied warranty/],
  ["CC0-1.0", /CC0 1\.0 Universal/],
  ["GPL-2.0", /GNU GENERAL PUBLIC LICENSE Version 2/],
  ["GPL-3.0", /GNU GENERAL PUBLIC LICENSE Version 3/],
  ["LGPL-3.0", /GNU LESSER GENERAL PUBLIC LICENSE Version 3/],
];

// [spec:drt:req:mobile.notices]
/** The licences whose texts `text` holds, told by phrases that nothing but the text itself has. */
export function licencesIn(text: string): string[] {
  const words = text.replace(/\s+/g, " ");
  return PHRASES.filter(([, phrase]) => phrase.test(words)).map(([id]) => id);
}

/** The text `licencesIn` knows the licence `id` by: a GPL's is the same `-only` and `-or-later`. */
export function textId(id: string): string {
  return id.replace(/-(only|or-later)$/, "");
}
