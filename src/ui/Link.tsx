import type { AnchorHTMLAttributes } from 'react';
import { navigate } from '../router.ts';

type Props = AnchorHTMLAttributes<HTMLAnchorElement> & { href: string };

/** An `<a>` that navigates without a page load, except for modified clicks. */
export function Link({ href, onClick, ...rest }: Props) {
  return (
    <a
      href={href}
      {...rest}
      onClick={(e) => {
        onClick?.(e);
        if (e.defaultPrevented || e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
        e.preventDefault();
        navigate(href);
      }}
    />
  );
}
