export function Placeholder({ title, note }: { title: string; note: string }) {
  return (
    <section className="page">
      <header className="page-head">
        <h1>{title}</h1>
        <p className="lead">{note}</p>
      </header>
    </section>
  );
}
