const nodes = tokens.filter(t => t !== ']' && t !== '}');
function size(v) {
  if (v.members) return v.members.reduce((n,p) => n + 1 + size(p[1]),1);
  if (v.items) return v.items.reduce((n,item) => n + size(item),1);
  return 1;
}
function kind(t) {
  if (t === '{') return 'OBJECT';
  if (t === '[') return 'ARRAY';
  if (t === 'null') return 'NULL';
  if (t[0] === '"') return 'VARCHAR';
  if (t === 'true' || t === 'false') return 'BOOLEAN';
  if (/[.eE]/.test(t) || BigInt(t) > 18446744073709551615n || BigInt(t) < -9223372036854775808n) return 'DOUBLE';
  return t[0] === '-' ? 'BIGINT' : 'UBIGINT';
}
let root = read(0), id = 0;
if (path !== '$') {
  id++;
  const match = (root.members || []).find(([k,v]) => {
    id++;
    if (k === path.slice(2)) return true;
    id += size(v);
    return false;
  });
  if (!match) return [];
  root = match[1];
}
