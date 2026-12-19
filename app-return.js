// The last step of a browser sign-in on Android: hands the one-time code to the app. The code is useless without the
// secret kept in the app, is not sent anywhere from here, and is removed from the address bar.
(function () {
  var given = new URLSearchParams(location.search);
  var pass = new URLSearchParams();
  ["s", "code", "error", "error_description"].forEach(function (k) { if (given.get(k)) pass.set(k, given.get(k)); });
  if (location.hash || location.search) history.replaceState(null, "", location.pathname);
  if (!pass.get("s") || !(pass.get("code") || pass.get("error"))) return;
  var link = "com.voiscrption.app://auth?" + pass.toString();
  var open = document.getElementById("open");
  open.href = link;
  open.hidden = false;
  document.getElementById("title").textContent = pass.get("code") ? "Almost done" : "Not signed in";
  document.getElementById("text").textContent = "Voiscription opens by itself. If it does not, tap the button.";
  location.href = link;
})();
