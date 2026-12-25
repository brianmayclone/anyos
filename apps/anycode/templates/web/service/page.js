const form = document.querySelector("form");
const input = document.querySelector("input");
const text = document.getElementById("text");

form?.addEventListener("submit", async (event) => {
  event.preventDefault();
  const name = encodeURIComponent(input?.value ?? "");
  const answer = await fetch(`/api/greeting?name=${name}`);
  if (text) text.textContent = (await answer.json()).text;
});
