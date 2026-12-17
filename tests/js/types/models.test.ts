import { describe, expect, test } from 'vite-plus/test';
import { isFile, type FileItem, type Folder, type Item, type Members } from '@/types/models';

function makeFile(overrides: Partial<FileItem> = {}): FileItem {
    return {
        created_at: '2026-12-03T00:00:00Z',
        folder_id: 1,
        id: 1,
        name: 'a.pdf',
        path: 'files/a.pdf',
        size: 123,
        _size: '123 Bytes',
        type: 'pdf',
        updated_at: '2026-12-03T00:00:00Z',
        upload_by: 'kiet',
        ...overrides,
    };
}

function makeFolder(overrides: Partial<Folder> = {}): Folder {
    const emptyMembers: Members = { admin: [], editors: [], viewers: [] };
    return {
        created_at: '2026-12-03T00:00:00Z',
        folder_id: null,
        id: 2,
        name: 'docs',
        updated_at: '2026-12-03T00:00:00Z',
        permission: 'read',
        app_list_user: emptyMembers,
        ...overrides,
    };
}

describe('isFile', () => {
    test('FileItem đầy đủ -> true', () => {
        expect(isFile(makeFile())).toBe(true);
    });
    test('Folder (không có key size) -> false', () => {
        expect(isFile(makeFolder())).toBe(false);
    });
    test('FileItem size: 0 -> true (file rỗng vẫn là file)', () => {
        expect(isFile(makeFile({ size: 0 }))).toBe(true);
    });
    test('folder + key size: undefined -> true (toán tử "in" chỉ kiểm tra sự tồn tại của key)', () => {
        const folderWithSizeKey = { ...makeFolder(), size: undefined } as unknown as Item;
        expect(isFile(folderWithSizeKey)).toBe(true);
    });
    test('Folder có field type nhưng không có size -> false', () => {
        expect(isFile(makeFolder({ type: 'link' }))).toBe(false);
    });
    test('FileItem type "link", size: 0 -> true', () => {
        expect(isFile(makeFile({ type: 'link', size: 0 }))).toBe(true);
    });
});
