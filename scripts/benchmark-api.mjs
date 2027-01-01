import http from 'node:http';
import fs from 'node:fs';

const HOST = process.env.BENCH_HOST || '127.0.0.1';
const PORT = Number(process.env.BENCH_PORT || 3001);
const CT = process.env.CLIENT_TOKEN;
const AT = process.env.APP_TOKEN;

const endpoints = [
  { name: 'GET /api/client/account', path: '/api/client/account', token: CT, accept: 'application/json' },
  { name: 'GET /api/client', path: '/api/client', token: CT, accept: 'application/json' },
  { name: 'GET /api/client/permissions', path: '/api/client/permissions', token: CT, accept: 'application/json' },
  { name: 'GET /api/application/users', path: '/api/application/users', token: AT, accept: 'application/json' },
  { name: 'GET /api/application/users/1', path: '/api/application/users/1', token: AT, accept: 'application/json' },
  { name: 'GET /api/client/servers/11111111-2222-4333-8444-555555555555', path: '/api/client/servers/11111111-2222-4333-8444-555555555555', token: CT, accept: 'application/json' },
  { name: 'GET /api/application/servers/1', path: '/api/application/servers/1', token: AT, accept: 'application/json' },
];
if (process.env.BENCH_INCLUDE_LOGIN === '1') {
  endpoints.push({ name: 'GET /auth/login', path: '/auth/login', token: null, accept: 'text/html' });
}
const OUT = process.env.BENCH_OUT || '/tmp/floud/bench-results.json';
const THROUGHPUT_MS = Number(process.env.BENCH_THROUGHPUT_MS || 8000);
const CONCURRENCY = Number(process.env.BENCH_CONCURRENCY || 16);

const agent = new http.Agent({ keepAlive: true, maxSockets: 64 });

function once(ep) {
  return new Promise((resolve) => {
    const headers = { Accept: ep.accept, Connection: 'keep-alive' };
    if (ep.token) headers.Authorization = `Bearer ${ep.token}`;
    const start = process.hrtime.bigint();
    const req = http.request({ host: HOST, port: PORT, path: ep.path, method: 'GET', headers, agent }, (res) => {
      let bytes = 0;
      res.on('data', (c) => { bytes += c.length; });
      res.on('end', () => {
        const ms = Number(process.hrtime.bigint() - start) / 1e6;
        resolve({ ms, status: res.statusCode, bytes });
      });
    });
    req.on('error', (e) => {
      const ms = Number(process.hrtime.bigint() - start) / 1e6;
      resolve({ ms, status: 0, error: String(e.message), bytes: 0 });
    });
    req.end();
  });
}

function pct(sorted, p) {
  if (sorted.length === 0) return 0;
  const i = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[i];
}

async function latencyRun(ep, n) {
  const samples = [];
  for (let i = 0; i < n; i++) samples.push(await once(ep));
  return summarize(samples, null);
}

async function throughputRun(ep, concurrency, durationMs) {
  const samples = [];
  const endAt = Date.now() + durationMs;
  async function worker() {
    while (Date.now() < endAt) {
      samples.push(await once(ep));
    }
  }
  const startAll = process.hrtime.bigint();
  await Promise.all(Array.from({ length: concurrency }, worker));
  const elapsed = Number(process.hrtime.bigint() - startAll) / 1e9;
  return summarize(samples, elapsed);
}

function summarize(samples, elapsed) {
  const ok = samples.filter((s) => s.status >= 200 && s.status < 400);
  const errs = samples.filter((s) => s.status === 0 || s.status >= 400);
  const lat = samples.map((s) => s.ms).sort((a, b) => a - b);
  const okLat = ok.map((s) => s.ms).sort((a, b) => a - b);
  const mean = lat.length ? lat.reduce((a, b) => a + b, 0) / lat.length : 0;
  const bytes = ok.reduce((a, b) => a + b.bytes, 0);
  const statuses = {};
  for (const s of samples) statuses[s.status] = (statuses[s.status] || 0) + 1;
  return {
    requests: samples.length,
    ok: ok.length,
    errors: errs.length,
    errorRatePct: samples.length ? Number(((errs.length / samples.length) * 100).toFixed(2)) : 0,
    statuses,
    meanMs: Number(mean.toFixed(2)),
    p50Ms: Number(pct(lat, 50).toFixed(2)),
    p95Ms: Number(pct(lat, 95).toFixed(2)),
    p99Ms: Number(pct(lat, 99).toFixed(2)),
    maxMs: Number((lat[lat.length - 1] || 0).toFixed(2)),
    okP50Ms: Number(pct(okLat, 50).toFixed(2)),
    okP95Ms: Number(pct(okLat, 95).toFixed(2)),
    okP99Ms: Number(pct(okLat, 99).toFixed(2)),
    rps: elapsed ? Number((samples.length / elapsed).toFixed(2)) : null,
    okRps: elapsed ? Number((ok.length / elapsed).toFixed(2)) : null,
    avgBytes: ok.length ? Math.round(bytes / ok.length) : 0,
    elapsedSec: elapsed ? Number(elapsed.toFixed(2)) : null,
  };
}

const results = { startedAt: new Date().toISOString(), host: HOST, port: PORT, endpoints: {} };

for (const ep of endpoints) {
  for (let i = 0; i < 20; i++) await once(ep);
  const latency = await latencyRun(ep, 200);
  const throughput = await throughputRun(ep, CONCURRENCY, THROUGHPUT_MS);
  results.endpoints[ep.name] = { latency, throughput };
  console.log(ep.name, JSON.stringify({
    latency: { p50: latency.p50Ms, p95: latency.p95Ms, errors: latency.errors, statuses: latency.statuses },
    throughput: { rps: throughput.rps, p50: throughput.p50Ms, p95: throughput.p95Ms, p99: throughput.p99Ms, errorRatePct: throughput.errorRatePct, statuses: throughput.statuses },
  }));
}

fs.writeFileSync(OUT, JSON.stringify(results, null, 2));
console.log('saved ' + OUT);
process.exit(0);
