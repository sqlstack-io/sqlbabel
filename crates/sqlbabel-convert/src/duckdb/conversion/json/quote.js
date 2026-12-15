function quote(s) {
  return JSON.stringify(s).replace(/\\(?:u[0-9a-f]{4}|.)/g,
    m => m.length === 6 ? m.slice(0, 2) + m.slice(2).toUpperCase() : m);
}
