const presets = {
  java: { protocol: "TCP", target: 25565, port: 25565 },
  bedrock: { protocol: "UDP", target: 19132, port: 19132 },
  web: { protocol: "TCP", target: 3000, port: 23000 },
};

const target = document.querySelector<HTMLElement>("#example-local")!;
const endpoint = document.querySelector<HTMLElement>("#example-public")!;
for (const option of document.querySelectorAll<HTMLInputElement>('input[name="service"]')) {
  option.addEventListener("change", () => {
    const preset = presets[option.value as keyof typeof presets];
    target.textContent = `${preset.protocol} · 127.0.0.1:${preset.target}`;
    endpoint.textContent = `relay.example.com:${preset.port}`;
  });
}

if (window.matchMedia("(prefers-reduced-motion: no-preference)").matches) {
  const observer = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (entry.isIntersecting) {
        entry.target.classList.add("enter-view");
        observer.unobserve(entry.target);
      }
    }
  }, { threshold: 0.25 });
  for (const element of document.querySelectorAll(
    ".path-grid article, .control > *, .section-head, .setup-grid li, .download-grid article, .faq details",
  )) {
    observer.observe(element);
  }
}
