// Pure sorting for the file browser (Requirements 18.3, 18.4).

export type SortColumn = 'name' | 'size' | 'modified';
export type SortDirection = 'asc' | 'desc';

export interface SortState {
    column: SortColumn;
    direction: SortDirection;
}

/** Default order: Name ascending. */
export const DEFAULT_SORT: SortState = { column: 'name', direction: 'asc' };

/** Minimal shape needed to sort; both `FileItem` and `Folder` satisfy it. */
export interface SortableItem {
    id: number;
    name: string;
    updated_at: string;
    size?: number;
}

/** Folders have no `size` field; files always do. */
function isFolder(item: SortableItem): boolean {
    return !('size' in item) || item.size === undefined;
}

function compareName(a: SortableItem, b: SortableItem): number {
    const byName = a.name.localeCompare(b.name, undefined, {
        numeric: true,
        sensitivity: 'base',
    });
    return byName !== 0 ? byName : a.id - b.id;
}

function compareByColumn(
    a: SortableItem,
    b: SortableItem,
    column: SortColumn,
): number {
    switch (column) {
        case 'size': {
            const diff = (a.size ?? 0) - (b.size ?? 0);
            return diff !== 0 ? diff : compareName(a, b);
        }
        case 'modified': {
            const ta = Date.parse(a.updated_at);
            const tb = Date.parse(b.updated_at);
            const diff =
                (Number.isNaN(ta) ? 0 : ta) - (Number.isNaN(tb) ? 0 : tb);
            return diff !== 0 ? diff : compareName(a, b);
        }
        default:
            return compareName(a, b);
    }
}

/**
 * Returns a new array: folders first, then files, each group ordered by
 * `column` in `direction`. The direction applies inside each group only;
 * folders always stay above files.
 */
export function sortItems<T extends SortableItem>(
    items: readonly T[],
    column: SortColumn,
    direction: SortDirection,
): T[] {
    const sign = direction === 'asc' ? 1 : -1;
    return [...items].sort((a, b) => {
        const fa = isFolder(a);
        const fb = isFolder(b);
        if (fa !== fb) return fa ? -1 : 1;
        return sign * compareByColumn(a, b, column);
    });
}

/** Clicking a new column sorts ascending; clicking the same column flips. */
export function nextSort(state: SortState, column: SortColumn): SortState {
    if (state.column === column) {
        return {
            column,
            direction: state.direction === 'asc' ? 'desc' : 'asc',
        };
    }
    return { column, direction: 'asc' };
}
