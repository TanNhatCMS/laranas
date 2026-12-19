// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { useState } from 'react';
import { afterEach, describe, expect, it } from 'vite-plus/test';
import { browserHistoryState, browserUrl, searchRequestBody } from '@/lib/browser/filters';
import type { BrowserFilters } from '@/lib/browser/types-admission';
import FilterChips from '@/components/FilterChips';
import SearchOptionsMenu from '@/components/SearchOptionsMenu';

afterEach(cleanup);

let latest: BrowserFilters = {};

function Harness({ initial = {} }: { initial?: BrowserFilters }) {
    const [filters, setFilters] = useState<BrowserFilters>(initial);
    latest = filters;
    return (
        <div>
            <SearchOptionsMenu filters={filters} onChange={setFilters} />
            <FilterChips filters={filters} onChange={setFilters} />
        </div>
    );
}

describe('search options menu and chips (Requirements 13.7, 13.8, 13.9)', () => {
    it('keeps the menu closed until the options button is used', () => {
        render(<Harness />);
        expect(screen.queryByRole('menu')).toBeNull();
        fireEvent.click(screen.getByRole('button', { name: 'Tùy chọn' }));
        expect(screen.getByRole('menu')).toBeTruthy();
    });

    it('adds a chip per filter set in the menu', () => {
        render(<Harness />);
        fireEvent.click(screen.getByRole('button', { name: 'Tùy chọn' }));
        fireEvent.change(screen.getByLabelText('Loại'), { target: { value: 'image' } });
        fireEvent.change(screen.getByLabelText('Từ ngày'), { target: { value: '2024-01-01' } });
        fireEvent.change(screen.getByLabelText('Đến ngày'), { target: { value: '2024-02-01' } });
        fireEvent.change(screen.getByLabelText('Chủ sở hữu (username)'), { target: { value: ' bob ' } });
        expect(latest).toEqual({ type: 'image', dateFrom: '2024-01-01', dateTo: '2024-02-01', owner: 'bob' });
        expect(screen.getByText('Type: image')).toBeTruthy();
        expect(screen.getByText('Date: 2024-01-01 – 2024-02-01')).toBeTruthy();
        expect(screen.getByText('Owner: bob')).toBeTruthy();
    });

    it('removes a chip and clears only that filter', () => {
        render(<Harness initial={{ type: 'image', owner: 'bob' }} />);
        fireEvent.click(screen.getByLabelText('Remove filter Type: image'));
        expect(latest).toEqual({ owner: 'bob' });
        expect(screen.queryByText('Type: image')).toBeNull();
        expect(screen.getByText('Owner: bob')).toBeTruthy();
    });

    it('removes both date bounds with the date chip', () => {
        render(<Harness initial={{ dateFrom: '2024-01-01', dateTo: '2024-02-01' }} />);
        fireEvent.click(screen.getByLabelText('Remove filter Date: 2024-01-01 – 2024-02-01'));
        expect(latest).toEqual({});
        expect(screen.queryByRole('list')).toBeNull();
    });

    it('clearing a menu field drops the filter', () => {
        render(<Harness initial={{ type: 'image' }} />);
        fireEvent.click(screen.getByRole('button', { name: 'Tùy chọn' }));
        fireEvent.change(screen.getByLabelText('Loại'), { target: { value: '' } });
        expect(latest).toEqual({});
    });

    it('keeps the search text out of the URL and history, and sends it in the body', () => {
        const filters = { type: 'image' };
        expect(browserUrl('/drive', filters, 'secret')).toBe('/drive?type=image');
        expect(JSON.stringify(browserHistoryState(filters, 'secret'))).not.toContain('secret');
        expect(searchRequestBody('secret', filters)).toEqual({ name: 'secret', type: 'image' });
    });
});
