import type { ActionContext, BrowserAction, BrowserItem, BrowserItemPermissions } from './types-actions';

export type { BrowserAction, ActionContext } from './types-actions';

/** Download right and no block-download flag (Requirement 10.12). */
export function canDownload(permissions: Pick<BrowserItemPermissions, 'canDownload' | 'blockDownload'>): boolean {
    return permissions.canDownload === true && permissions.blockDownload !== true;
}

/** Actions a single item permits, never more than the API would accept. */
function itemActions(item: BrowserItem): Set<BrowserAction> {
    const p = item.permissions;
    const out = new Set<BrowserAction>();
    if (p.canView !== false) {
        out.add('open');
        out.add('copy');
        out.add('star');
        out.add('details');
        if (item.kind === 'file') out.add('preview');
    }
    if (canDownload(p)) out.add('download');
    if (p.canShare) out.add('share');
    if (p.canEdit && !p.readOnly) {
        out.add('rename');
        out.add('move');
        out.add('cut');
        out.add('delete');
    }
    return out;
}

/**
 * Toolbar and menu actions for a Selection: the intersection of the actions
 * permitted for every item; rename needs exactly one item; paste depends on
 * the clipboard and the open folder only.
 */
export function availableActions(selection: readonly BrowserItem[], context: ActionContext = {}): BrowserAction[] {
    const result: BrowserAction[] = [];
    if (context.clipboardHasItems && context.openFolderEditable) result.push('paste');
    if (selection.length === 0) return result;

    let common = itemActions(selection[0]);
    for (let i = 1; i < selection.length; i++) {
        const next = itemActions(selection[i]);
        common = new Set([...common].filter((a) => next.has(a)));
    }
    if (selection.length > 1) {
        common.delete('rename');
        common.delete('preview');
        common.delete('details');
    }
    return [...result, ...common];
}
