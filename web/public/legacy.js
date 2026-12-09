// Links from Forward It 0.3.1 and earlier point at sections of the old one-page site.
(function () {
  if (location.pathname !== "/") return;
  var h = location.hash, to = null;
  if (h === "#setup" || h.indexOf("#step-") === 0) to = "/setup/" + (h === "#setup" ? "" : h);
  else if (h === "#downloads" || h === "#windows" || h === "#linux") to = "/download/" + (h === "#downloads" ? "" : h);
  else if (h === "#faq" || h === "#troubleshoot") to = "/help/";
  if (to) location.replace(to);
})();
