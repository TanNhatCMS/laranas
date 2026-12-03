// List/grid view preference stored in localStorage (Requirement 18.2).

export type ViewMode = 'list' | 'grid';

export const VIEW_MODE_STORAGE_KEY = 'laranas.viewMode';

/** Used when nothing valid is stored or storage is unavailable. */
export const DEFAULT_VIEW_MODE: ViewMode = 'list';

type StorageLike = Pick<Storage, 'getItem' | 'setItem'>;

function defaultStorage(): StorageLike | null {
    try {
        return typeof localStorage === 'undefined' ? null : localStorage;
    } catch {
        return null; // access can throw (privacy mode, sandboxed frames)
    }
}

export function isViewMode(value: unknown): value is ViewMode {
    return value === 'list' || value === 'grid';
}

export function readViewMode(storage: StorageLike | null = defaultStorage()): ViewMode {
    if (!storage) return DEFAULT_VIEW_MODE;
    try {
        const raw = storage.getItem(VIEW_MODE_STORAGE_KEY);
        return isViewMode(raw) ? raw : DEFAULT_VIEW_MODE;
    } catch {
        return DEFAULT_VIEW_MODE;
    }
}

/** Returns true when the value was stored. */
export function writeViewMode(
    mode: ViewMode,
    storage: StorageLike | null = defaultStorage(),
): boolean {
    if (!storage) return false;
    try {
        storage.setItem(VIEW_MODE_STORAGE_KEY, mode);
        return true;
    } catch {
        return false;
    }
}
