const express = require('express');
const { z } = require('zod');
const Database = require('better-sqlite3');

const db = new Database('bench_node.db');
db.exec(
  'CREATE TABLE IF NOT EXISTS bench_items (id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, price_cents INTEGER NOT NULL)'
);
const insertStmt = db.prepare('INSERT INTO bench_items (title, price_cents) VALUES (?, ?)');

const CreateBenchItemSchema = z.object({
  title: z.string().min(3),
  price_cents: z.number().int().min(1).max(1_000_000),
});

const app = express();
app.use(express.json());

app.get('/api/v1/bench/ping', (_req, res) => {
  res.json({ ok: true, framework: 'Express (Node.js)' });
});

app.post('/api/v1/bench/items', (req, res) => {
  const parsed = CreateBenchItemSchema.safeParse(req.body);
  if (!parsed.success) {
    return res.status(422).json({ error: parsed.error.flatten() });
  }
  const { title, price_cents } = parsed.data;
  const info = insertStmt.run(title, price_cents);
  res.status(201).json({ id: Number(info.lastInsertRowid), title, price_cents });
});

app.listen(3103, '127.0.0.1', () => {
  console.log('Node benchmark listening on 127.0.0.1:3103');
});
