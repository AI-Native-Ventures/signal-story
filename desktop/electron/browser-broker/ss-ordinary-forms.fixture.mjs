// Ordinary forms for measuring what the field gate (ss-fields.mjs, R97) costs.
// None of them holds a password, a code or a card: every field here is
// something an agent should be able to fill. They are written the way real
// sites write them (labels, placeholders only, autocomplete or none, framework
// classes), including shapes that are expected to hand over.
export const ORDINARY_FORMS = [
  [
    "signup-newsletter-labels",
    `<form class="row g-3" action="/subscribe" method="post">
      <div class="col"><label class="form-label" for="fn">First name</label><input class="form-control" id="fn" name="first_name" type="text"></div>
      <div class="col"><label class="form-label" for="ln">Last name</label><input class="form-control" id="ln" name="last_name" type="text"></div>
      <div class="col-12"><label class="form-label" for="em">Email address</label><input class="form-control" id="em" name="email" type="email"></div>
      <button class="btn btn-primary" type="submit">Subscribe</button></form>`,
  ],
  [
    "newsletter-email-only-placeholder",
    `<form action="/join" method="post"><input type="email" name="email" placeholder="Enter your email"><button>Join</button></form>`,
  ],
  [
    "newsletter-email-label-autocomplete",
    `<form action="/join" method="post"><label for="e">Email</label><input id="e" type="email" name="EMAIL" autocomplete="email"><button>Join</button></form>`,
  ],
  [
    "contact-labels",
    `<form action="/contact" method="post">
      <label for="n">Name</label><input id="n" name="name" type="text">
      <label for="e">Email</label><input id="e" name="email" type="email">
      <label for="s">Subject</label><input id="s" name="subject" type="text">
      <label for="m">Message</label><textarea id="m" name="message" rows="5"></textarea>
      <button type="submit">Send</button></form>`,
  ],
  [
    "contact-placeholders-only",
    `<form action="/contact" method="post">
      <input type="text" name="your-name" placeholder="Your name">
      <input type="email" name="your-email" placeholder="Your email">
      <textarea name="your-message" placeholder="Your message"></textarea>
      <button type="submit">Send</button></form>`,
  ],
  [
    "contact-autocomplete",
    `<form action="/contact" method="post">
      <input type="text" name="fullname" autocomplete="name" aria-label="Full name">
      <input type="email" name="mail" autocomplete="email" aria-label="Email">
      <textarea name="msg" aria-label="Message"></textarea></form>`,
  ],
  [
    "contact-wordpress-cf7",
    `<form class="wpcf7-form" action="/#wpcf7" method="post">
      <p><label> Your name<br><span class="wpcf7-form-control-wrap" data-name="your-name"><input type="text" name="your-name" size="40" class="wpcf7-form-control wpcf7-text"></span></label></p>
      <p><label> Your email<br><span class="wpcf7-form-control-wrap"><input type="email" name="your-email" size="40" class="wpcf7-form-control wpcf7-email"></span></label></p>
      <p><label> Subject<br><input type="text" name="your-subject" size="40"></label></p>
      <p><label> Your message (optional)<br><textarea name="your-message" cols="40" rows="10"></textarea></label></p></form>`,
  ],
  [
    "checkout-address-autocomplete",
    `<form action="/checkout" method="post">
      <label for="a">Full name</label><input id="a" name="ship_name" autocomplete="shipping name">
      <label for="b">Address line 1</label><input id="b" name="ship_a1" autocomplete="shipping address-line1">
      <label for="c">Address line 2</label><input id="c" name="ship_a2" autocomplete="shipping address-line2">
      <label for="d">City</label><input id="d" name="ship_city" autocomplete="shipping address-level2">
      <label for="f">Province</label><input id="f" name="ship_prov" autocomplete="shipping address-level1">
      <label for="g">Postal code</label><input id="g" name="ship_zip" autocomplete="shipping postal-code" inputmode="numeric" maxlength="4">
      <label for="h">Country</label><input id="h" name="ship_country" autocomplete="shipping country-name"></form>`,
  ],
  [
    "checkout-address-labels-only",
    `<form action="/checkout" method="post">
      <label for="a">Full name</label><input id="a" name="name" type="text">
      <label for="b">Street address</label><input id="b" name="street" type="text">
      <label for="d">City</label><input id="d" name="city" type="text">
      <label for="f">Province</label><input id="f" name="province" type="text">
      <label for="g">Postal code</label><input id="g" name="postal_code" type="text">
      <label for="h">Country</label><input id="h" name="country" type="text"></form>`,
  ],
  [
    "checkout-address-postal-numeric-no-autocomplete",
    `<form action="/checkout" method="post">
      <label for="d">City</label><input id="d" name="city" type="text">
      <label for="g">Postal code</label><input id="g" name="zip" type="text" inputmode="numeric" pattern="[0-9]{4}" maxlength="4"></form>`,
  ],
  [
    "checkout-phone-tel-autocomplete",
    `<form action="/checkout" method="post"><label for="p">Phone number</label><input id="p" type="tel" name="phone" autocomplete="tel"></form>`,
  ],
  [
    "checkout-phone-tel-no-autocomplete",
    `<form action="/checkout" method="post"><label for="p">Phone number</label><input id="p" type="tel" name="phone"></form>`,
  ],
  [
    "checkout-woocommerce",
    `<form class="woocommerce-checkout" action="/checkout" method="post">
      <p class="form-row"><label for="billing_first_name">First name&nbsp;<abbr class="required" title="required">*</abbr></label><input type="text" class="input-text" name="billing_first_name" id="billing_first_name" autocomplete="given-name"></p>
      <p class="form-row"><label for="billing_address_1">Street address&nbsp;<abbr class="required" title="required">*</abbr></label><input type="text" class="input-text" name="billing_address_1" id="billing_address_1" autocomplete="address-line1"></p>
      <p class="form-row"><label for="billing_city">Town / City&nbsp;<abbr class="required" title="required">*</abbr></label><input type="text" class="input-text" name="billing_city" id="billing_city" autocomplete="address-level2"></p>
      <p class="form-row"><label for="billing_postcode">Postcode / ZIP&nbsp;<abbr class="required" title="required">*</abbr></label><input type="text" class="input-text" name="billing_postcode" id="billing_postcode" autocomplete="postal-code"></p>
      <p class="form-row"><label for="billing_email">Email address&nbsp;<abbr class="required" title="required">*</abbr></label><input type="email" class="input-text" name="billing_email" id="billing_email" autocomplete="email"></p>
      <p class="form-row"><label for="order_comments">Order notes&nbsp;<span class="optional">(optional)</span></label><textarea name="order_comments" id="order_comments" rows="2"></textarea></p></form>`,
  ],
  [
    "coupon-field",
    `<form action="/cart" method="post"><label for="c">Discount code</label><input id="c" name="coupon_code" type="text"><button>Apply</button></form>`,
  ],
  [
    "search-type-search-placeholder",
    `<form role="search" action="/s"><input type="search" name="s" class="search-field" placeholder="Search"></form>`,
  ],
  [
    "search-text-aria-label",
    `<form role="search" action="/s"><input type="text" name="q" aria-label="Search"></form>`,
  ],
  [
    "search-text-placeholder-only",
    `<form action="/s"><input type="text" name="q" placeholder="Search products..."></form>`,
  ],
  [
    "comment-wordpress",
    `<form action="/wp-comments-post.php" method="post" id="commentform">
      <p><label for="comment">Comment <span class="required">*</span></label><textarea id="comment" name="comment" cols="45" rows="8" required></textarea></p>
      <p><label for="author">Name <span class="required">*</span></label><input id="author" name="author" type="text" size="30" required></p>
      <p><label for="email">Email <span class="required">*</span></label><input id="email" name="email" type="email" size="30" required></p>
      <p><label for="url">Website</label><input id="url" name="url" type="url" size="30"></p></form>`,
  ],
  [
    "post-composer-contenteditable",
    `<div role="dialog"><div contenteditable="true" role="textbox" aria-label="What’s on your mind?" data-placeholder="What’s on your mind?"></div><button>Post</button></div>`,
  ],
  [
    "post-composer-textarea-label",
    `<form action="/posts" method="post"><label for="t">Post title</label><input id="t" name="title" type="text"><label for="b">Post text</label><textarea id="b" name="body"></textarea></form>`,
  ],
  [
    "post-composer-unlabelled",
    `<form action="/posts" method="post"><input type="text" name="title" placeholder="Add title"><div contenteditable="true" data-placeholder="Start writing"></div></form>`,
  ],
  [
    "review-reply",
    `<form action="/reply" method="post"><textarea name="reply" aria-label="Write a reply"></textarea><button>Reply</button></form>`,
  ],
  [
    "scheduler-datetime",
    `<form action="/schedule" method="post"><label for="t">Post text</label><textarea id="t" name="text"></textarea><label for="when">Schedule for</label><input id="when" name="when" type="datetime-local"></form>`,
  ],
  [
    "booking-with-guests-number",
    `<form action="/book" method="post">
      <label for="n">Name</label><input id="n" name="name" type="text">
      <label for="e">Email</label><input id="e" name="email" type="email">
      <label for="d">Date</label><input id="d" name="date" type="date">
      <label for="g">Number of guests</label><input id="g" name="guests" type="number" min="1" max="20"></form>`,
  ],
  [
    "survey-comments",
    `<form action="/survey" method="post">
      <fieldset><legend>How was your visit?</legend><label><input type="radio" name="r" value="1"> Good</label><label><input type="radio" name="r" value="2"> Bad</label></fieldset>
      <label for="c">Comments</label><textarea id="c" name="comments"></textarea></form>`,
  ],
  [
    "profile-details",
    `<form action="/profile" method="post">
      <label for="f">First name</label><input id="f" name="first" type="text">
      <label for="l">Last name</label><input id="l" name="last" type="text">
      <label for="c">Company</label><input id="c" name="company" type="text">
      <label for="j">Job title</label><input id="j" name="job" type="text">
      <label for="w">Website</label><input id="w" name="site" type="url">
      <label for="bio">Bio</label><textarea id="bio" name="bio"></textarea></form>`,
  ],
  [
    "business-hours",
    `<form action="/hours" method="post"><label for="o">Opens</label><input id="o" name="opens" type="time"><label for="c">Closes</label><input id="c" name="closes" type="time"></form>`,
  ],
  [
    "business-details-google",
    `<form action="/business" method="post">
      <label for="b">Business name</label><input id="b" name="business_name" type="text">
      <label for="cat">Category</label><select id="cat" name="category"><option>Cafe</option></select>
      <label for="ph">Phone</label><input id="ph" name="phone" type="text">
      <label for="w">Website</label><input id="w" name="website" type="text">
      <label for="a">Address</label><input id="a" name="address" type="text"></form>`,
  ],
  [
    "shipping-selects",
    `<form action="/ship" method="post">
      <label for="co">Country</label><select id="co" name="country" autocomplete="country"><option>South Africa</option></select>
      <label for="st">State</label><select id="st" name="state"><option>Gauteng</option></select></form>`,
  ],
  [
    "gift-message",
    `<form action="/gift" method="post"><label for="g">Gift message</label><textarea id="g" name="gift"></textarea></form>`,
  ],
  [
    "quote-request",
    `<form action="/quote" method="post">
      <label for="a">Name</label><input id="a" name="name" type="text">
      <label for="b">Company</label><input id="b" name="company" type="text">
      <label for="c">Email</label><input id="c" name="email" type="email">
      <label for="d">Phone</label><input id="d" name="phone" type="text">
      <label for="e">Message</label><textarea id="e" name="message"></textarea>
      <label for="f">How did you hear about us?</label><select id="f" name="source"><option>Google</option></select></form>`,
  ],
  [
    "signin-email-first-step",
    `<form action="/signin/identifier" method="post"><label for="i">Email or phone</label><input id="i" name="identifier" type="email" autocomplete="username"></form>`,
  ],
  [
    "contact-afrikaans",
    `<form action="/kontak" method="post"><label for="n">Naam</label><input id="n" name="naam"><label for="e">E-pos</label><input id="e" name="epos" type="email"><label for="m">Boodskap</label><textarea id="m" name="boodskap"></textarea></form>`,
  ],
  [
    "contact-french",
    `<form action="/contact" method="post"><label for="n">Nom</label><input id="n" name="nom"><label for="e">Courriel</label><input id="e" name="courriel" type="email"><label for="m">Message</label><textarea id="m" name="message"></textarea></form>`,
  ],
  [
    "contact-zulu",
    `<form action="/xhumana" method="post"><label for="n">Igama</label><input id="n" name="igama"><label for="e">I-imeyili</label><input id="e" name="imeyili" type="email"><label for="m">Umlayezo</label><textarea id="m" name="umlayezo"></textarea></form>`,
  ],
  [
    "contact-portuguese",
    `<form action="/contato" method="post"><label for="n">Nome</label><input id="n" name="nome"><label for="e">E-mail</label><input id="e" name="email" type="email"><label for="m">Mensagem</label><textarea id="m" name="mensagem"></textarea></form>`,
  ],
  [
    "react-style-no-labels-aria",
    `<div class="Field"><input type="text" class="css-1a2b3c" name="businessName" aria-label="Business name"><input type="text" class="css-1a2b3c" name="contactEmail" aria-label="Email address"></div>`,
  ],
  [
    "quantity-stepper",
    `<form action="/cart" method="post"><label for="q">Quantity</label><input id="q" name="qty" type="number" min="1" value="1"></form>`,
  ],
  [
    "state-abbreviation-maxlength-2",
    `<form action="/addr" method="post"><label for="s">State</label><input id="s" name="state" type="text" maxlength="2"></form>`,
  ],
  [
    "orders-filter-search",
    `<div class="toolbar"><input type="search" class="form-control form-control-sm" placeholder="Filter orders" aria-label="Filter orders"></div>`,
  ],
  // ---- added for R98: shapes that real pages have around their forms
  [
    "skip-link-main-tabindex-minus-one",
    `<a href="#m">Skip to content</a><main id="m" tabindex="-1"><form role="search" action="/s"><label for="s">Search</label><input id="s" type="search" name="s"></form></main>`,
  ],
  [
    "card-grid-tabindex-zero",
    `<div class="grid"><div class="card" tabindex="0"><h3>Plan A</h3></div><div class="card" tabindex="0"><h3>Plan B</h3></div></div><form action="/contact" method="post"><label for="e">Email</label><input id="e" type="email" name="email" autocomplete="email"></form>`,
  ],
  [
    "role-button-tabindex-menu",
    `<div role="button" tabindex="0" aria-label="Menu">Menu</div><form action="/s"><input type="search" name="q"></form>`,
  ],
  [
    "ordinary-maxlengths",
    `<form action="/contact" method="post"><label for="n">Name</label><input id="n" name="name" maxlength="50"><label for="e">Email</label><input id="e" name="email" type="email" autocomplete="email" maxlength="100"><label for="m">Message</label><textarea id="m" name="message" maxlength="255"></textarea></form>`,
  ],
  [
    "name-maxlength-15",
    `<form action="/contact" method="post"><label for="n">Name</label><input id="n" name="name" maxlength="15"></form>`,
  ],
  [
    "phone-text-maxlength-15",
    `<form action="/contact" method="post"><label for="p">Phone number</label><input id="p" name="phone" type="text" maxlength="15"></form>`,
  ],
  [
    "address-placeholder-example",
    `<form action="/ship" method="post"><label for="a">Address</label><input id="a" name="address" placeholder="e.g. 12 Main Street"></form>`,
  ],
  [
    "email-placeholder-example",
    `<form action="/join" method="post"><label for="e">Email</label><input id="e" name="email" type="email" autocomplete="email" placeholder="name@example.com"></form>`,
  ],
  [
    "phone-placeholder-international",
    `<form action="/ship" method="post"><label for="p">Phone</label><input id="p" name="phone" type="text" placeholder="+27 82 000 0000"></form>`,
  ],
  [
    "name-placeholder-required-asterisk",
    `<form action="/contact" method="post"><label for="n">Name</label><input id="n" name="name" placeholder="Name *"></form>`,
  ],
  [
    "terms-text-3000-in-form",
    `<form action="/join" method="post"><p>${"Please read these terms of service before you subscribe to our newsletter. ".repeat(40)}</p><label for="e">Email</label><input id="e" name="email" type="email" autocomplete="email"></form>`,
  ],
  [
    "terms-text-30000-in-form",
    `<form action="/join" method="post"><p>${"Please read these terms of service before you subscribe to our newsletter. ".repeat(400)}</p><label for="e">Email</label><input id="e" name="email" type="email" autocomplete="email"></form>`,
  ],
  [
    "undefined-custom-elements-around-form",
    `<site-header><nav><a href="/">Home</a></nav></site-header><form action="/join" method="post"><label for="e">Email</label><input id="e" name="email" type="email" autocomplete="email"></form><site-footer>Footer</site-footer>`,
  ],
  [
    "dialog-tabindex-minus-one",
    `<div role="dialog" tabindex="-1" aria-label="Subscribe"><form action="/join" method="post"><label for="e">Email</label><input id="e" name="email" type="email" autocomplete="email"></form></div>`,
  ],
  [
    "aria-labelledby-heading-label",
    `<h2 id="h">Subject</h2><form action="/contact" method="post"><input name="subject" aria-labelledby="h"></form>`,
  ],
];
