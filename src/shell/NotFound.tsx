import { Link } from '../ui/Link.tsx';

export function NotFound() {
  return (
    <div className="tb-page">
      <h1 className="tb-page__title">Nothing here</h1>
      <p className="tb-muted">This page doesn't exist, or it was deleted. <Link href="/">Go home</Link></p>
    </div>
  );
}
