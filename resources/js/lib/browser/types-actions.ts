/** Local types shared by actions.ts, dnd.ts, shortcuts.ts and rename.ts. */

export type ItemKind = 'folder' | 'file';

export interface BrowserItemPermissions {
    /** Item may be viewed or opened. */
    canView?: boolean;
    /** Edit right: rename, move, cut, delete, paste into. */
    canEdit: boolean;
    /** Download right. */
    canDownload: boolean;
    /** Share right (admin on the folder). */
    canShare?: boolean;
    /** Item is read-only for the current user (lock icon). */
    readOnly?: boolean;
    /** Share link carries a block-download flag. */
    blockDownload?: boolean;
}

export interface BrowserItem {
    /** Unique key across kinds, for example `folder:3` or `file:9`. */
    key: string;
    id: number | string;
    kind: ItemKind;
    name: string;
    permissions: BrowserItemPermissions;
}

export type BrowserAction =
    | 'open'
    | 'preview'
    | 'download'
    | 'rename'
    | 'move'
    | 'cut'
    | 'copy'
    | 'paste'
    | 'delete'
    | 'share'
    | 'star'
    | 'details';

export interface ActionContext {
    /** True when the clipboard holds items to paste into the open folder. */
    clipboardHasItems?: boolean;
    /** User has edit rights on the open folder (needed for paste). */
    openFolderEditable?: boolean;
}
