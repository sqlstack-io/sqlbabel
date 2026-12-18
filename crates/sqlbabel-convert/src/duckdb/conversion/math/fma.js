function fma(a, b, c) {
  if (!Number.isFinite(a) || !Number.isFinite(b) || !Number.isFinite(c)) return a * b + c;
  const view = new DataView(new ArrayBuffer(8));
  const parts = (v) => {
    view.setFloat64(0, v);
    const bits = view.getBigUint64(0);
    const exponent = Number((bits >> 52n) & 2047n);
    let mantissa = bits & ((1n << 52n) - 1n);
    if (exponent) mantissa |= 1n << 52n;
    return [bits >> 63n ? -mantissa : mantissa, exponent ? exponent - 1075 : -1074];
  };
  const [ma, ea] = parts(a), [mb, eb] = parts(b), [mc, ec] = parts(c);
  const low = Math.min(ea + eb, ec);
  let n = ((ma * mb) << BigInt(ea + eb - low)) + (mc << BigInt(ec - low));
  if (n === 0n) return a * b + c;
  const negative = n < 0n;
  if (negative) n = -n;
  const shift = Math.max(n.toString(2).length - 53, -1074 - low);
  let q = n, exponent = low;
  if (shift > 0) {
    q = n >> BigInt(shift);
    const rest = n - (q << BigInt(shift)), half = 1n << BigInt(shift - 1);
    if (rest > half || (rest === half && (q & 1n))) q += 1n;
    exponent += shift;
  }
  const value = Number(q) * 2 ** exponent;
  return negative ? -value : value;
}
