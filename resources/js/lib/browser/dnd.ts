import type { BrowserItem } from './types-actions';

export type DropRejection = 'target-is-dragged' | 'target-in-dragged-folder' | 'no-edit-rights';

export type DropResult = { ok: true } | { ok: false; reason: DropRejection };

export interface DropTarget {
    key: string;
    canEdit: boolean;
}

/**
 * Validates a drop of `dragged` onto folder `target`.
 * `targetAncestry` holds the keys of the target's ancestor folders, as sent
 * with the folder listing.
 */
export function validateDrop(
    dragged: readonly BrowserItem[],
    target: DropTarget,
    targetAncestry: readonly string[],
): DropResult {
    const draggedKeys = new Set(dragged.map((d) => d.key));
    if (draggedKeys.has(target.key)) return { ok: false, reason: 'target-is-dragged' };
    for (const ancestor of targetAncestry) {
        if (draggedKeys.has(ancestor)) return { ok: false, reason: 'target-in-dragged-folder' };
    }
    if (!target.canEdit) return { ok: false, reason: 'no-edit-rights' };
    return { ok: true };
}

/** Dragging an item outside the Selection replaces the Selection with it. */
export function selectionForDrag(selectedKeys: readonly string[], dragKey: string): string[] {
    return selectedKeys.includes(dragKey) ? [...selectedKeys] : [dragKey];
}
