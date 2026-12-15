const invalid = "BigQuery cannot parse this JSON, which DuckDB reads: it holds a trailing comma, NaN, Infinity, a number past the double range or nesting past 500 levels";
// Validate syntax without using the parsed object: it collapses repeated names.
try { JSON.parse(doc); } catch (_) { throw new Error(invalid); }
const tokens = doc.match(/"(?:[^"\\]|\\.)*"|[{}\[\]]|[^\s,{}\[\]:"]+/g);
let i = 0;
function read(depth) {
  if (depth > 500) throw new Error(invalid);
  const t = tokens[i++];
  if (t === '{') {
    const members = [];
    while (tokens[i] !== '}') members.push([JSON.parse(tokens[i++]), read(depth + 1)]);
    i++;
    return {members};
  }
  if (t === '[') {
    const items = [];
    while (tokens[i] !== ']') items.push(read(depth + 1));
    i++;
    return {items};
  }
