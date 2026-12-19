// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vite-plus/test';
import { searchRequestBody } from '@/lib/browser/filters';
import FilterChips from '@/components/FilterChips';

afterEach(cleanup);

describe('FilterChips', () => {
    it('renders nothing without filters', () => {
        const { container } = render(<FilterChips filters={{}} onChange={() => undefined} />);
        expect(container.firstChild).toBeNull();
    });

    it('removes only the clicked chip', () => {
        const onChange = vi.fn();
        render(<FilterChips filters={{ type: 'image', owner: 'bob' }} onChange={onChange} />);
        fireEvent.click(screen.getByLabelText('Remove filter Type: image'));
        expect(onChange).toHaveBeenCalledWith({ owner: 'bob' });
    });

    it('builds the request body with filters', () => {
        expect(searchRequestBody('a', { type: 'image', dateFrom: '2024-01-01', owner: 'bob' })).toEqual({
            name: 'a',
            type: 'image',
            date_from: '2024-01-01',
            owner: 'bob',
        });
    });
});
