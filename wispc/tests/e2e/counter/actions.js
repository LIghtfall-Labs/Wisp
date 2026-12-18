const b = document.querySelectorAll("button");
for (let i = 0; i < 10; i++) b[0].click();
b[1].click();
const inp = document.querySelector("input");
inp.value = "Sam";
inp.dispatchEvent(new Event("input"));
