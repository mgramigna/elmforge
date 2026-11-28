/**
 * A minimal XML reader, enough for the vendored ELM XSDs: elements, attributes, text, comments,
 * processing instructions, CDATA, and the predefined and numeric entities. No DTDs, no namespaces
 * beyond keeping each `prefix:name` as written.
 */

export interface XmlElement {
  name: string;
  attrs: Record<string, string>;
  children: XmlElement[];
  /** Concatenated character data directly inside this element. */
  text: string;
}

export function parseXml(src: string, file: string): XmlElement {
  let i = 0;
  const fail = (msg: string): never => {
    const line = src.slice(0, i).split("\n").length;
    throw new Error(`${file}:${line}: ${msg}`);
  };
  const root: XmlElement = { name: "#document", attrs: {}, children: [], text: "" };
  const stack: XmlElement[] = [root];

  while (i < src.length) {
    if (src.startsWith("<!--", i)) {
      const end = src.indexOf("-->", i);
      if (end < 0) fail("unterminated comment");
      i = end + 3;
    } else if (src.startsWith("<![CDATA[", i)) {
      const end = src.indexOf("]]>", i);
      if (end < 0) fail("unterminated CDATA");
      stack[stack.length - 1].text += src.slice(i + 9, end);
      i = end + 3;
    } else if (src.startsWith("<?", i)) {
      const end = src.indexOf("?>", i);
      if (end < 0) fail("unterminated processing instruction");
      i = end + 2;
    } else if (src.startsWith("<!", i)) {
      fail("DTD declarations are not supported");
    } else if (src.startsWith("</", i)) {
      const end = src.indexOf(">", i);
      if (end < 0) fail("unterminated end tag");
      const name = src.slice(i + 2, end).trim();
      const open = stack.pop();
      if (!open || open.name !== name) fail(`mismatched end tag </${name}>`);
      i = end + 1;
    } else if (src[i] === "<") {
      i++;
      const nameMatch = /^[A-Za-z_][\w.:-]*/.exec(src.slice(i, i + 200));
      if (!nameMatch) fail("bad start tag");
      const el: XmlElement = { name: nameMatch![0], attrs: {}, children: [], text: "" };
      i += el.name.length;
      for (;;) {
        while (/\s/.test(src[i] ?? "")) i++;
        if (src.startsWith("/>", i)) {
          i += 2;
          stack[stack.length - 1].children.push(el);
          break;
        }
        if (src[i] === ">") {
          i++;
          stack[stack.length - 1].children.push(el);
          stack.push(el);
          break;
        }
        const attr = /^([A-Za-z_][\w.:-]*)\s*=\s*("([^"]*)"|'([^']*)')/.exec(src.slice(i));
        if (!attr) fail(`bad attribute in <${el.name}>`);
        el.attrs[attr![1]] = decodeEntities(attr![3] ?? attr![4], fail);
        i += attr![0].length;
      }
    } else {
      const end = src.indexOf("<", i);
      const stop = end < 0 ? src.length : end;
      stack[stack.length - 1].text += decodeEntities(src.slice(i, stop), fail);
      i = stop;
    }
  }
  if (stack.length !== 1) fail(`unclosed <${stack[stack.length - 1].name}>`);
  const top = root.children;
  if (top.length !== 1) fail("expected exactly one root element");
  return top[0];
}

function decodeEntities(s: string, fail: (msg: string) => never): string {
  return s.replace(/&(#x[0-9a-fA-F]+|#[0-9]+|[a-z]+);/g, (_, ent: string) => {
    if (ent.startsWith("#x")) return String.fromCodePoint(parseInt(ent.slice(2), 16));
    if (ent.startsWith("#")) return String.fromCodePoint(parseInt(ent.slice(1), 10));
    const named: Record<string, string> = { lt: "<", gt: ">", amp: "&", quot: '"', apos: "'" };
    return named[ent] ?? fail(`unknown entity &${ent};`);
  });
}
