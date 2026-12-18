document.querySelector("button").click();
console.log("stored: " + localStorage.getItem("wisp:count") + " " + localStorage.getItem("wisp:tags"));
// the test profile persists, so leave storage empty for the next run
localStorage.clear();
