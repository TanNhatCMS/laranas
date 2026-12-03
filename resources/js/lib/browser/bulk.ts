import type { BulkItemResult, BulkSummary } from './types-admission';

/** Split bulk action results into applied items and listed failures. */
export function summariseBulk(results: readonly BulkItemResult[]): BulkSummary {
    const applied: BulkItemResult[] = [];
    const failures: BulkSummary['failures'] = [];
    for (const r of results) {
        if (r.ok) {
            applied.push(r);
        } else {
            failures.push({ id: r.id, name: r.name, reason: r.reason ?? 'Unknown error' });
        }
    }
    return { applied, failures };
}
