const presets = {
  java: { protocol: "TCP", target: 25565, port: 20000 },
  bedrock: { protocol: "UDP", target: 19132, port: 20001 },
  web: { protocol: "TCP", target: 3000, port: 20002 },
};

const target = document.querySelector<HTMLElement>("#example-local");
const endpoint = document.querySelector<HTMLElement>("#example-public");
const values = document.querySelector<HTMLElement>(".sample dl");

if (target && endpoint) {
  for (const option of document.querySelectorAll<HTMLInputElement>('input[name="service"]')) {
    option.addEventListener("change", () => {
      if (!option.checked) return;
      const preset = presets[option.value as keyof typeof presets];
      if (!preset) return;
      target.textContent = `${preset.protocol} · 127.0.0.1:${preset.target}`;
      endpoint.textContent = `relay.example.com:${preset.port}`;
      if (values) {
        values.classList.remove("is-updated");
        void values.offsetWidth;
        values.classList.add("is-updated");
      }
    });
  }
}
