// Shared prop types for BrowserShell (19.1) and MainList (19.2).
import type { BrowserAction } from '../lib/browser/actions';
import type { ItemKey, Selection } from '../lib/browser/selection';
import type { SortColumn, SortState } from '../lib/browser/sort';
import type { ViewMode } from '../lib/browser/viewPrefs';
import type { BrowserItem } from '../lib/browser/types-actions';
import type { BulkFailure } from '../lib/browser/types-admission';
import type { Item } from '../types/models';

export type { BrowserAction, ItemKey, Selection, SortColumn, SortState, ViewMode, BrowserItem, Item };

/** Where a drag is dropped: a folder row/tile or a breadcrumb segment. */
export interface DropTarget {
    folderId: number;
}

export interface MainListHandlers {
    /** Header click on a sortable column. */
    onSortChange: (column: SortColumn) => void;
    /** Row or select-all checkbox, and click selection. */
    onSelectionChange: (selection: Selection) => void;
    /** Open a folder or preview a file (double click / Enter / tap). */
    onOpen: (item: Item) => void;
    /** Right click, long press or the per-row "..." button. Coordinates are viewport pixels. */
    onContextMenu: (item: Item, position: { x: number; y: number }) => void;
    /** Dragged keys dropped on a folder row, tile or breadcrumb segment. */
    onDropItems: (draggedKeys: readonly ItemKey[], target: DropTarget) => void;
}

export interface MainListProps extends MainListHandlers {
    items: Item[];
    view: ViewMode;
    sort: SortState;
    selection: Selection;
    /** Permission and read-only data per key, from the page. */
    browserItems?: ReadonlyMap<ItemKey, BrowserItem>;
}

export interface BreadcrumbSegment {
    /** null for the root ("Home"). */
    folderId: number | null;
    name: string;
}

export interface EmptyStateContent {
    title: string;
    description: string;
}

export type { BulkFailure };
