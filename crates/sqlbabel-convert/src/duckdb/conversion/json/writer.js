const pretty = op === 'pretty';
function write(v, indent) {
  if (typeof v === 'string') return v;
  const deeper = pretty ? indent + '    ' : '';
  const body = [];
  if (v.members) {
    for (const [k,x] of v.members) {
      if (op === 'strip_nulls' && x === 'null') continue;
      body.push(quote(k) + (pretty ? ': ' : ':') + write(x,deeper));
    }
  } else for (const x of v.items) body.push(write(x,deeper));
  const sep = pretty && body.length ? '\n' + deeper : '';
  return (v.members ? '{' : '[') + sep + body.join(',' + sep) + (sep ? '\n' + indent : '') + (v.members ? '}' : ']');
}
