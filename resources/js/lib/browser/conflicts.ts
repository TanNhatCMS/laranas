import type { BatchFile, ConflictDecision, ConflictResolution } from './types-admission';

/**
 * Return `name` with a numeric suffix, "base (n).ext", unique among `existing`.
 * Returns `name` unchanged when it is already unique. The extension is the part
 * after the last dot, ignoring a leading dot.
 */
export function keepBothName(name: string, existing: Iterable<string>): string {
    const taken = existing instanceof Set ? (existing as Set<string>) : new Set(existing);
    if (!taken.has(name)) return name;
    const dot = name.lastIndexOf('.');
    const base = dot > 0 ? name.slice(0, dot) : name;
    const ext = dot > 0 ? name.slice(dot) : '';
    let n = 1;
    while (taken.has(`${base} (${n})${ext}`)) n += 1;
    return `${base} (${n})${ext}`;
}

/**
 * Apply conflict decisions to a batch. Decisions are consumed one per
 * conflicting file, in batch order; once a decision has `applyToAll`, it is used
 * for every remaining conflict. A conflict with no decision available is skipped.
 */
export function resolveConflicts<T extends BatchFile>(
    batch: readonly T[],
    existingNames: Iterable<string>,
    decisions: readonly ConflictDecision[],
): ConflictResolution<T> {
    const existing = new Set(existingNames);
    // Reserve every batch name too, so a keep-both name never collides with a later file.
    const used = new Set(existing);
    for (const f of batch) used.add(f.name);
    const enqueue: ConflictResolution<T>['enqueue'] = [];
    const skipped: T[] = [];
    let next = 0;
    let sticky: ConflictDecision['action'] | null = null;

    for (const file of batch) {
        if (!existing.has(file.name)) {
            used.add(file.name);
            enqueue.push({ file, name: file.name, replace: false });
            continue;
        }
        let action: ConflictDecision['action'];
        if (sticky) {
            action = sticky;
        } else {
            const d = decisions[next++];
            action = d ? d.action : 'skip';
            if (d?.applyToAll) sticky = d.action;
        }
        if (action === 'skip') {
            skipped.push(file);
        } else if (action === 'replace') {
            enqueue.push({ file, name: file.name, replace: true });
        } else {
            const name = keepBothName(file.name, used);
            used.add(name);
            enqueue.push({ file, name, replace: false });
        }
    }
    return { enqueue, skipped };
}
