export function versionAssetReferences(source, name, version) {
  let output = "";
  let cursor = 0;
  while (true) {
    const nameStart = source.indexOf(name, cursor);
    if (nameStart < 0) return output + source.slice(cursor);

    const nameEnd = nameStart + name.length;
    output += source.slice(cursor, nameEnd);
    cursor = nameEnd;

    if (source.startsWith("?v=", cursor)) {
      const terminator = source.slice(cursor).search(/["'\s),\]]/u);
      cursor += terminator < 0 ? source.length - cursor : terminator;
      output += `?v=${version}`;
    } else if (source.startsWith("?", cursor)) {
      const terminator = source.slice(cursor).search(/["'\s),\]]/u);
      const queryEnd = terminator < 0 ? source.length : cursor + terminator;
      output += source.slice(cursor, queryEnd);
      cursor = queryEnd;
    } else {
      output += `?v=${version}`;
    }
  }
}
