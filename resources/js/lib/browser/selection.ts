// Pure selection reducer (Requirements 18.8, 18.9, 18.10).
// Keys are `file:<id>` or `folder:<id>`. All functions return new objects.

export type ItemKey = `file:${number}` | `folder:${number}`;

export interface Selection {
    /** Selected keys in selection order, no duplicates. */
    keys: readonly ItemKey[];
    /** Last toggled or replaced key, or null. */
    anchor: ItemKey | null;
}

export const EMPTY_SELECTION: Selection = { keys: [], anchor: null };

export interface KeyedItem {
    id: number;
    /** Present on files only. */
    size?: number;
}

/** Key for an item. Files carry `size`; folders do not. */
export function itemKey(item: KeyedItem): ItemKey {
    return 'size' in item && item.size !== undefined
        ? `file:${item.id}`
        : `folder:${item.id}`;
}

export function isSelected(sel: Selection, key: ItemKey): boolean {
    return sel.keys.includes(key);
}

/** Row checkbox: add the key, or remove it if present. */
export function toggle(sel: Selection, key: ItemKey): Selection {
    if (sel.keys.includes(key)) {
        return {
            keys: sel.keys.filter((k) => k !== key),
            anchor: sel.anchor === key ? null : sel.anchor,
        };
    }
    return { keys: [...sel.keys, key], anchor: key };
}

/** Header checkbox or Ctrl/Cmd+A: every item of the open folder. */
export function selectAll(folderItems: readonly KeyedItem[]): Selection {
    const keys = Array.from(new Set(folderItems.map(itemKey)));
    return { keys, anchor: keys.length > 0 ? keys[keys.length - 1] : null };
}

/** Selection becomes exactly the given keys. */
export function replace(keys: readonly ItemKey[]): Selection {
    const unique = Array.from(new Set(keys));
    return {
        keys: unique,
        anchor: unique.length > 0 ? unique[unique.length - 1] : null,
    };
}

export function clear(): Selection {
    return EMPTY_SELECTION;
}

/**
 * Context menu on an item: unchanged when the item is already selected,
 * otherwise the selection becomes that item only (18.8).
 */
export function contextMenuOn(sel: Selection, item: KeyedItem): Selection {
    const key = itemKey(item);
    return sel.keys.includes(key) ? sel : replace([key]);
}

/**
 * Drops keys that are no longer visible (navigation, filter change, removal).
 * Returns the same object when nothing changes.
 */
export function prune(
    sel: Selection,
    visible: Iterable<ItemKey>,
): Selection {
    const visibleSet = new Set(visible);
    const keys = sel.keys.filter((k) => visibleSet.has(k));
    if (keys.length === sel.keys.length) return sel;
    return {
        keys,
        anchor: sel.anchor !== null && visibleSet.has(sel.anchor)
            ? sel.anchor
            : null,
    };
}
