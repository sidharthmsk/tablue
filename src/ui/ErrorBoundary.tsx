import { Component, type ReactNode } from 'react';

/** Shows a message instead of a blank page when a view fails to render. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state: { error: Error | null } = { error: null };

  static getDerivedStateFromError(error: Error) {
    return { error };
  }

  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div className="tb-page">
        <p className="tb-form-error">This view couldn't be shown. Reload the page to try again.</p>
        <p className="tb-muted">{this.state.error.message}</p>
      </div>
    );
  }
}
