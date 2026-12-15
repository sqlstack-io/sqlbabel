  if (t[0] === '"') return quote(JSON.parse(t));
  if (t === '-0') return '0';
  if (/^-?[0-9].*[.eE]/.test(t)) {
    const n = Number(t);
    if (!Number.isFinite(n)) return t;
    if (Object.is(n, -0)) return '-0.0';
    const text = String(n).replace('e+', 'e');
    return Number.isInteger(n) && !text.includes('e') ? text + '.0' : text;
  }
  return t;
}
