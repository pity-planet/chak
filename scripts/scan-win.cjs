const fs = require('node:fs')
const path = require('node:path')
const { USERNAME, COMPUTERNAME } = process.env
if (!USERNAME || !COMPUTERNAME) throw Error('Missing Windows identity')
// A name of one or two letters stands in every file by itself; then only the folder that carries it tells anything.
const alone = [USERNAME, COMPUTERNAME].filter(s => s.length > 2)
const homes = ['C:\\Users\\' + USERNAME + '\\', 'C:/Users/' + USERNAME + '/', 'C:\\\\Users\\\\' + USERNAME + '\\\\']
const needles = [...alone, ...homes].map(s => s.toLowerCase())
function scan(file) {
  if (fs.statSync(file).isDirectory()) {
    for (const child of fs.readdirSync(file)) scan(path.join(file, child))
    return
  }
  const b = fs.readFileSync(file)
  const matches = s => {
    const lower = s.toLowerCase()
    return needles.some(n => {
      if (n.length >= 4) return lower.includes(n)
      // Short hostnames also occur by chance in machine code and compressed fonts.
      // Include standalone strings, path fragments and longer printable runs.
      for (let i = lower.indexOf(n); i !== -1; i = lower.indexOf(n, i + 1)) {
        const end = i + n.length
        if (!i || end === lower.length || /[\0\r\n\t]/.test(lower[i-1] + lower[end])) return true
        let left = i, right = end
        while (left && /[ -~]/.test(lower[left-1])) left--
        while (right < lower.length && /[ -~]/.test(lower[right])) right++
        if (right - left >= 8 || lower[right] === '\0' ||
            left === 0 || right === lower.length ||
            lower.slice(left, right).includes('\\\\') ||
            lower.slice(left, right).includes('://')) return true
      }
      return false
    })
  }
  const wide = bytes => {
    const pairs = bytes.subarray(0, bytes.length - bytes.length % 2)
    return matches(pairs.toString('utf16le')) ||
      matches(Buffer.from(pairs).swap16().toString('utf16le'))
  }
  if (matches(b.toString('latin1')) || wide(b) || wide(b.subarray(1))) {
    console.error('Private identifier in', path.basename(file))
    process.exitCode = 1
  }
}
process.argv.slice(2).forEach(scan)
