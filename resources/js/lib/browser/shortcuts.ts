export type ShortcutCommand =
    | 'open'
    | 'rename'
    | 'delete'
    | 'select-all'
    | 'copy'
    | 'cut'
    | 'paste'
    | 'close-preview'
    | 'close-menu'
    | 'clear-selection';

export interface KeyEventLike {
    key: string;
    ctrlKey?: boolean;
    metaKey?: boolean;
    altKey?: boolean;
}

export interface FocusContext {
    /** Focus is in an input, textarea or contenteditable element. */
    inTextField?: boolean;
    /** A dialog is open. */
    dialogOpen?: boolean;
    selectionCount: number;
    /** Selected item may be renamed (single item, edit rights, not read-only). */
    canRename?: boolean;
    /** Whole Selection may be deleted. */
    canDelete?: boolean;
    /** Whole Selection may be cut. */
    canCut?: boolean;
    clipboardHasItems?: boolean;
    openFolderEditable?: boolean;
    previewOpen?: boolean;
    menuOpen?: boolean;
}

/** True when the active DOM element is a text field or contenteditable. */
export function isTextFieldTarget(el: unknown): boolean {
    const e = el as { tagName?: string; isContentEditable?: boolean } | null;
    if (!e || typeof e !== 'object') return false;
    const tag = (e.tagName ?? '').toUpperCase();
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || e.isContentEditable === true;
}

/** Maps a key event to a command, or `null` when no command applies. */
export function resolveShortcut(event: KeyEventLike, focus: FocusContext): ShortcutCommand | null {
    const mod = (event.ctrlKey === true || event.metaKey === true) && event.altKey !== true;
    const key = event.key;

    if (key === 'Escape') {
        // Escape inside a dialog still closes the dialog (handled by the dialog).
        if (focus.dialogOpen) return null;
        if (focus.previewOpen) return 'close-preview';
        if (focus.menuOpen) return 'close-menu';
        if (focus.selectionCount > 0) return 'clear-selection';
        return null;
    }

    if (focus.inTextField || focus.dialogOpen) return null;

    if (mod) {
        switch (key.toLowerCase()) {
            case 'a':
                return 'select-all';
            case 'c':
                return focus.selectionCount > 0 ? 'copy' : null;
            case 'x':
                return focus.selectionCount > 0 && focus.canCut !== false ? 'cut' : null;
            case 'v':
                return focus.clipboardHasItems && focus.openFolderEditable !== false ? 'paste' : null;
            default:
                return null;
        }
    }
    if (event.ctrlKey || event.metaKey || event.altKey) return null;

    switch (key) {
        case 'Enter':
            return focus.selectionCount === 1 ? 'open' : null;
        case 'F2':
            return focus.selectionCount === 1 && focus.canRename ? 'rename' : null;
        case 'Delete':
            return focus.selectionCount > 0 && focus.canDelete ? 'delete' : null;
        default:
            return null;
    }
}
