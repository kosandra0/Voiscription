/* The page that the links in Voiscription's mails open (confirm an email address, choose a new password). It works on any
   device. The link brings a one-time token in the part of the address after #, which is never sent to a server; it is used
   here once, to save the new password with the account service, and then removed from the address. Nothing is stored. */
(function () {
  "use strict";
  var API = "https://cysgsjcpfpikgytptscr.supabase.co";
  var KEY = "sb_publishable_xZHHd7Xc4cfcJLh5eTdKbg_3fASVBva"; // public by design: the app holds the same one

  var hash = new URLSearchParams(location.hash.replace(/^#/, ""));
  var query = new URLSearchParams(location.search);
  var token = hash.get("access_token") || "";
  var kind = hash.get("type") || "";
  var failure = hash.get("error_description") || query.get("error_description") || hash.get("error") || query.get("error") || "";
  var hadCode = !!query.get("code");
  // The token must not stay in the address bar or the history.
  if (location.hash || location.search) history.replaceState(null, "", location.pathname);

  var title = document.getElementById("title");
  var text = document.getElementById("text");
  var form = document.getElementById("form");
  var problem = document.getElementById("problem");
  var save = document.getElementById("save");

  function say(heading, body) {
    title.textContent = heading;
    text.textContent = body;
  }
  function fail(message) {
    problem.textContent = message;
    problem.hidden = false;
  }

  if (failure) {
    say("This link did not work", "It has expired or was already used. Open Voiscription and ask for a new mail. The link in a mail works once, for a short time.");
  } else if (kind === "recovery" && token) {
    say("Choose a new password", "Type the password you want to sign in with. Then open Voiscription and sign in with your email and this password.");
    form.hidden = false;
    document.getElementById("pw1").focus();
  } else if (token || hadCode || kind === "signup" || kind === "email_change") {
    say("Your email address is confirmed", "Open Voiscription, choose Continue with email, and sign in with your email and password. You can close this page.");
  }

  form.addEventListener("submit", function (e) {
    e.preventDefault();
    problem.hidden = true;
    var a = document.getElementById("pw1").value;
    var b = document.getElementById("pw2").value;
    if (a.length < 8 || a.length > 72) return fail("A password needs 8 to 72 characters.");
    if (a !== b) return fail("The two passwords are not the same.");
    save.disabled = true;
    save.textContent = "Saving…";
    fetch(API + "/auth/v1/user", {
      method: "PUT",
      headers: { apikey: KEY, Authorization: "Bearer " + token, "Content-Type": "application/json" },
      body: JSON.stringify({ password: a })
    })
      .then(function (r) {
        return r.json().catch(function () { return {}; }).then(function (j) { return { ok: r.ok, body: j }; });
      })
      .then(function (r) {
        if (r.ok) {
          token = "";
          form.hidden = true;
          say("Your password is saved", "Open Voiscription, choose Continue with email, and sign in with your email and this password. You can close this page.");
          return;
        }
        save.disabled = false;
        save.textContent = "Save the password";
        var why = (r.body && (r.body.msg || r.body.message || r.body.error_description)) || "";
        fail(why ? "The password was not saved: " + why : "The password was not saved. Ask for a new mail in the app and try again.");
      })
      .catch(function () {
        save.disabled = false;
        save.textContent = "Save the password";
        fail("The account service could not be reached. Check your connection and try again.");
      });
  });
})();
