// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vite-plus/test';
import {
    HoverActions,
    SelectionBar,
    itemMenuItems,
    useItemShortcuts,
    type ActionItem,
    type ActionSupport,
    type ItemAction,
} from '@/components/drive/itemActions';
import { stubAntdBrowserApis } from '../antdEnv';

beforeAll(stubAntdBrowserApis);
afterEach(cleanup);

const file: ActionItem = { id: 5, name: 'a.pdf', kind: 'file', starred: false };
const folder: ActionItem = { id: 2, name: 'Kho', kind: 'folder' };
const all: ActionSupport = {
    supported: new Set<ItemAction>([
        'preview',
        'open-tab',
        'open-folder',
        'rename',
        'share',
        'copy-link',
        'move',
        'shortcut',
        'star',
        'details',
        'activity',
        'location',
        'download',
        'trash',
        'not-helpful',
    ]),
    reason: { copy: 'Máy chủ chưa hỗ trợ tạo bản sao.' },
};

type MenuEntry = { key?: string; disabled?: boolean; children?: MenuEntry[]; onClick?: () => void; type?: string };

function keys(items: MenuEntry[] | undefined): string[] {
    return (items ?? []).filter((i) => i.type !== 'divider').map((i) => String(i.key));
}

describe('itemMenuItems', () => {
    it('follows the Drive menu with submenus for a file', () => {
        const items = itemMenuItems(file, all, () => undefined) as MenuEntry[];
        expect(keys(items)).toEqual([
            'open',
            'rename',
            'copy',
            'share-group',
            'organize',
            'info',
            'download',
            'trash',
            'not-helpful',
        ]);
        const sub = (key: string) => keys(items.find((i) => i.key === key)?.children);
        expect(sub('open')).toEqual(['preview', 'open-tab']);
        expect(sub('share-group')).toEqual(['share', 'copy-link']);
        expect(sub('organize')).toEqual(['move', 'shortcut', 'star']);
        expect(sub('info')).toEqual(['details', 'activity', 'location']);
    });

    it('disables unsupported entries and runs the chosen action', () => {
        const run = vi.fn();
        const items = itemMenuItems(file, all, run) as MenuEntry[];
        expect(items.find((i) => i.key === 'copy')?.disabled).toBe(true);
        items.find((i) => i.key === 'rename')?.onClick?.();
        expect(run).toHaveBeenCalledWith('rename');
    });

    it('opens a folder instead of previewing it, and has no download', () => {
        const items = itemMenuItems(folder, all, () => undefined) as MenuEntry[];
        expect(keys(items.find((i) => i.key === 'open')?.children)).toEqual(['open-folder']);
        expect(keys(items)).not.toContain('download');
    });
});

describe('HoverActions and SelectionBar', () => {
    it('shows share, download, rename and star for a file', () => {
        const run = vi.fn();
        render(<HoverActions item={file} support={all} run={run} />);
        for (const name of ['Chia sẻ', 'Tải xuống', 'Đổi tên', 'Thêm vào mục Có gắn dấu sao']) {
            expect(screen.getByRole('button', { name })).toBeTruthy();
        }
        fireEvent.click(screen.getByRole('button', { name: 'Tải xuống' }));
        expect(run).toHaveBeenCalledWith('download');
    });

    it('the selection bar clears and runs its quick actions', () => {
        const run = vi.fn();
        const onClear = vi.fn();
        render(<SelectionBar item={file} support={all} run={run} onClear={onClear} />);
        expect(screen.getByText('đã chọn 1 mục')).toBeTruthy();
        fireEvent.click(screen.getByRole('button', { name: 'Chuyển vào thùng rác' }));
        expect(run).toHaveBeenCalledWith('trash');
        fireEvent.click(screen.getByRole('button', { name: 'Bỏ chọn' }));
        expect(onClear).toHaveBeenCalled();
    });
});

function ShortcutHost({ run }: { run: (a: ItemAction) => void }) {
    useItemShortcuts(file, all, run);
    return <input aria-label="field" />;
}

describe('useItemShortcuts', () => {
    it('maps Ctrl+Alt keys, Delete and Alt+V then A, but not while typing', () => {
        const run = vi.fn();
        render(<ShortcutHost run={run} />);
        fireEvent.keyDown(document, { key: 'e', ctrlKey: true, altKey: true });
        fireEvent.keyDown(document, { key: 'Delete' });
        fireEvent.keyDown(document, { key: 'v', altKey: true });
        fireEvent.keyDown(document, { key: 'a' });
        expect(run.mock.calls.map((c) => c[0])).toEqual(['rename', 'trash', 'activity']);
        fireEvent.keyDown(screen.getByLabelText('field'), { key: 'Delete' });
        expect(run).toHaveBeenCalledTimes(3);
    });
});
