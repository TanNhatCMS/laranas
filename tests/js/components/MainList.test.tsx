// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vite-plus/test';
import MainList from '@/components/MainList';
import { makeFile, makeFolder } from './shellTestFixtures';

afterEach(cleanup);

const items = [
    makeFile(1, 'b.txt', 500, { updated_at: '2024-03-01T00:00:00Z' }),
    makeFolder(10, 'Zeta'),
    makeFile(2, 'a.txt', 900, { updated_at: '2024-02-01T00:00:00Z' }),
    makeFolder(11, 'Alpha'),
];

const order = () => screen.getAllByRole('listitem').map((li) => li.getAttribute('data-testid'));

describe('MainList sorting (Requirements 18.3, 18.4)', () => {
    it('renders folders first, each group by name ascending by default', () => {
        render(<MainList items={items} />);
        expect(order()).toEqual(['row-folder-11', 'row-folder-10', 'row-file-2', 'row-file-1']);
        const nameHeader = screen.getByRole('button', { name: /Tên/ });
        expect(nameHeader.getAttribute('aria-sort')).toBe('ascending');
    });

    it('keeps folders above files when sorting by size in both directions', () => {
        render(<MainList items={items} />);
        const sizeHeader = screen.getByRole('button', { name: /Kích cỡ tệp/ });
        fireEvent.click(sizeHeader);
        expect(sizeHeader.getAttribute('aria-sort')).toBe('ascending');
        expect(order().slice(2)).toEqual(['row-file-1', 'row-file-2']);
        expect(
            order()
                .slice(0, 2)
                .every((id) => id?.startsWith('row-folder')),
        ).toBe(true);

        fireEvent.click(sizeHeader);
        expect(sizeHeader.getAttribute('aria-sort')).toBe('descending');
        expect(order().slice(2)).toEqual(['row-file-2', 'row-file-1']);
        expect(
            order()
                .slice(0, 2)
                .every((id) => id?.startsWith('row-folder')),
        ).toBe(true);
    });

    it('sorts by modified date and shows the direction indicator on the active header', () => {
        render(<MainList items={items} />);
        const modified = screen.getByRole('button', { name: /Ngày sửa đổi/ });
        fireEvent.click(modified);
        expect(order().slice(2)).toEqual(['row-file-2', 'row-file-1']);
        expect(within(modified).getByText(/↑/)).toBeTruthy();
        fireEvent.click(modified);
        expect(within(modified).getByText(/↓/)).toBeTruthy();
        expect(order().slice(2)).toEqual(['row-file-1', 'row-file-2']);
    });

    it('renders folders first in the grid view too', () => {
        render(<MainList items={items} view="grid" />);
        expect(order()).toEqual(['tile-folder-11', 'tile-folder-10', 'tile-file-2', 'tile-file-1']);
    });
});

describe('MainList selection checkboxes (Requirement 18.9)', () => {
    it('select-all checks every row and a second click clears it', () => {
        render(<MainList items={items} />);
        const all = screen.getByLabelText('Chọn tất cả') as HTMLInputElement;
        fireEvent.click(all);
        expect(screen.getAllByRole('listitem').every((li) => li.getAttribute('aria-selected') === 'true')).toBe(true);
        fireEvent.click(all);
        expect(screen.getAllByRole('listitem').every((li) => li.getAttribute('aria-selected') === 'false')).toBe(true);
    });
});
