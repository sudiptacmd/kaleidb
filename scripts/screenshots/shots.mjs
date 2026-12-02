import { item, openItem } from './lib.mjs';

/** Expand a connection (connect) and wait for its tree. */
export async function connect(p, name) {
  await openItem(p, name);
  await p.waitForTimeout(700);
}
export async function expandIfClosed(p, name) {
  const it = item(p, name);
  if ((await it.getAttribute('aria-expanded')) !== 'true') await it.click();
  await p.waitForTimeout(500);
}

export const SHOTS = [
  ['01', 'welcome', async (p) => { await p.waitForTimeout(500); }],
  ['02', 'table-grid', async (p) => {
    await connect(p, 'Acme · staging');
    await expandIfClosed(p, 'public');
    await item(p, 'users').dblclick();
    await p.waitForTimeout(1200);
    await clickCell(p, 6, 1);
    await p.getByRole('button', { name: 'Toggle row detail' }).click();
    await p.waitForTimeout(700);
  }],
  ['03', 'inline-edit-pending', async (p) => {
    await openUsers(p);
    await clickCell(p, 2, 2);
    await p.keyboard.press('Enter');
    await p.keyboard.press('Control+a');
    await p.keyboard.type('Chloé Patel-Rivera');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(200);
    await clickCell(p, 4, 4);
    await p.keyboard.press('Enter');
    await p.keyboard.press('Control+a');
    await p.keyboard.type('team');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(400);
    await p.getByRole('button', { name: 'Review SQL' }).click();
    await p.waitForTimeout(900);
  }],

  ['04', 'query-editor', async (p) => {
    await connect(p, 'Acme · staging');
    await expandIfClosed(p, 'public');
    await p.keyboard.press('Control+t');
    await p.waitForTimeout(700);
    await typeSql(p, `SELECT u.country, count(DISTINCT u.id) AS customers, count(o.id) AS orders, round(sum(o.total), 2) AS revenue
FROM users u
JOIN orders o ON o.user_id = u.id
WHERE o.status = 'paid'
GROUP BY u.country
ORDER BY revenue DESC
LIMIT 12;`);
    await p.keyboard.press('Control+Enter');
    await p.waitForTimeout(1800);
  }],
  ['05', 'chart', async (p) => {
    await connect(p, 'Acme · staging');
    await expandIfClosed(p, 'public');
    await expandIfClosed(p, /^\s*analytics\b/);
    await item(p, 'daily_metrics').dblclick();
    await p.waitForTimeout(1200);
    await p.getByRole('tab', { name: 'Chart' }).click();
    await p.waitForTimeout(1200);
    await p.locator('.ybtn').click();
    await p.locator('.ypop [role=option]').filter({ hasText: 'signups' }).click();
    await p.locator('.ypop [role=option]').filter({ hasText: 'active_users' }).click();
    await p.keyboard.press('Escape');
    await p.mouse.click(1200, 800); // close popover
    await p.getByRole('button', { name: /^Area/i }).first().click().catch(() => {});
    await p.waitForTimeout(900);
  }],
  ['06', 'er-diagram', async (p) => {
    await connect(p, 'Acme · staging');
    await palette(p, 'ER diagram');
    await p.waitForTimeout(1800);
    await p.getByRole('button', { name: 'Fit' }).click();
    await p.waitForTimeout(600);
    await p.getByLabel('Find a table').fill('orders');
    await p.locator('.results .res').first().click();
    await p.waitForTimeout(700);
    // selecting centres the table; Fit again so the whole diagram is centred with the selection highlighted
    await p.getByRole('button', { name: 'Fit' }).click();
    await p.mouse.move(1000, 18);
    await p.waitForTimeout(600);
  }],
  ['07', 'query-builder', async (p) => {
    await connect(p, 'Acme · staging');
    await p.keyboard.press('Control+t');
    await p.waitForTimeout(600);
    await p.getByRole('radio', { name: 'Build' }).or(p.getByRole('button', { name: 'Build' })).first().click();
    await p.waitForTimeout(600);
    await p.locator('.pick-btn').click();
    await p.getByRole('option', { name: /^orders/ }).click();
    await p.waitForTimeout(600);
    await p.locator('button.sug').filter({ hasText: /Join users/ }).first().click();
    await p.waitForTimeout(400);
    // give the builder room: drag the splitter down
    const sep = p.locator('[role=separator]').last();
    const bb = await sep.boundingBox();
    await p.mouse.move(bb.x + bb.width / 2, bb.y + bb.height / 2);
    await p.mouse.down(); await p.mouse.move(bb.x + 300, bb.y + 330, { steps: 8 }); await p.mouse.up();
    await p.waitForTimeout(400);
    for (const c of [/^\s*status/, /^\s*total/, /^\s*created_at/, /^\s*email/]) await p.locator('.col').filter({ hasText: c }).first().locator('input[type=checkbox]').check();
    await p.getByRole('button', { name: 'Add filter' }).click();
    await p.waitForTimeout(300);
    await p.locator('select[aria-label="Filter column"]').selectOption({ label: 'orders.status' }).catch(async () => {
      const v = await p.locator('select[aria-label="Filter column"]').locator('option').evaluateAll((o) => o.find((x) => /status/.test(x.textContent))?.value);
      await p.locator('select[aria-label="Filter column"]').selectOption(v);
    });
    await p.locator('input[aria-label=Value]').fill('paid');
    await p.locator('#qb-limit').fill('50');
    await p.waitForTimeout(300);
    await p.keyboard.press('Control+Enter');
    await p.waitForTimeout(1500);
    await p.locator('.col').first().scrollIntoViewIfNeeded();
    await p.evaluate(() => document.querySelectorAll('*').forEach((e) => { if (e.scrollTop > 0 && !e.closest('.sb') && !e.closest('[role=grid]') && e.tagName !== 'HTML' && e.tagName !== 'BODY') e.scrollTop = 0; }));
    await p.waitForTimeout(300);
  }],
  ['08', 'mongo-documents', async (p) => {
    await connect(p, 'Events');
    await expandIfClosed(p, 'app');
    await item(p, 'users').dblclick();
    await p.waitForTimeout(1500);
    await p.getByLabel('Mongo filter').fill('{ "plan": "pro", "loginCount": { "$gt": 4 } }');
    await p.getByRole('button', { name: 'Apply' }).click();
    await p.waitForTimeout(900);
    await p.locator('.jn, [role=treeitem]').first().waitFor().catch(() => {});
  }],
  ['09', 'redis-key', async (p) => {
    await connect(p, 'Cache');
    await expandIfClosed(p, /^\s*0\b/);
    await expandIfClosed(p, /^\s*leaderboard\b/);
    await item(p, /weekly/).dblclick();
    await p.waitForTimeout(1500);
  }],
  ['10', 'vector-map', async (p) => {
    await connect(p, 'Embeddings');
    await item(p, 'docs').dblclick();
    await p.waitForTimeout(2000);
    await p.locator('svg[aria-label^="2D projection"] circle').nth(4).click({ force: true });
    await p.waitForTimeout(500);
    await p.getByRole('button', { name: 'Find similar' }).click();
    await p.waitForTimeout(1200);
  }],
  ['11', 'command-palette', async (p) => {
    await openUsers(p);
    await p.keyboard.press('Control+k');
    await p.waitForTimeout(400);
    await p.keyboard.type('que', { delay: 40 });
    await p.waitForTimeout(500);
  }],
  ['12', 'connection-dialog', async (p) => {
    await p.keyboard.press('Control+Shift+N');
    await p.waitForTimeout(600);
    await p.locator('#cx-url').fill('postgres://analyst@db.acme.io:5432/acme');
    await p.waitForTimeout(600);
  }],
  ['13', 'mcp', async (p) => {
    await p.getByText('MCP', { exact: true }).first().click();
    await p.waitForTimeout(1200);
  }],
  ['14', 'prod-safety', async (p) => {
    await connect(p, 'Acme · production');
    await p.keyboard.press('Control+t');
    await p.waitForTimeout(600);
    await typeSql(p, "DELETE FROM orders;");
    await p.keyboard.press('Control+Enter');
    await p.waitForTimeout(1200);
  }],
];

export async function dumpTree(p) { console.log(await p.locator('.sb [role=treeitem]').allInnerTexts()); }
export async function typeSql(p, text) {
  await p.locator('.cm-content').first().click();
  await p.keyboard.type(text, { delay: 0 });
  await p.keyboard.press('Escape');
}

export async function openUsers(p) {
  await connect(p, 'Acme · staging');
  await expandIfClosed(p, 'public');
  await item(p, 'users').dblclick();
  await p.waitForTimeout(1200);
}
/** Click grid cell by row index (0-based) and column index (0 = first data column). */
export async function clickCell(p, r, c) {
  await p.locator(`[role=grid] [role=row][aria-rowindex="${r + 2}"] [role=gridcell]`).nth(c).click();
}

export async function palette(p, text) {
  await p.keyboard.press('Control+k');
  await p.waitForTimeout(400);
  await p.keyboard.type(text, { delay: 20 });
  await p.waitForTimeout(300);
  await p.keyboard.press('Enter');
}
