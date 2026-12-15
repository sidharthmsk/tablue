import type { ReactNode } from 'react';

export function AuthLayout({ title, children }: { title: string; children: ReactNode }) {
  return (
    <main className="tb-auth">
      <div className="tb-auth__card">
        <img className="tb-auth__mark" src="/favicon.svg" alt="" />
        <h1 className="tb-auth__title">{title}</h1>
        {children}
      </div>
    </main>
  );
}
