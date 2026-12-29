package main

import (
	"strings"
	"testing"

	D "github.com/miekg/dns"
	"github.com/sagernet/sing-box/adapter"
	R "github.com/sagernet/sing-box/route/rule"
)

// A DNS policy matcher uses the actual domain predicate, which has always
// rejected empty metadata before running its regex. The internal all-domain
// expression therefore needs no empty-string match. Test the public wire
// representation as well: control bytes are escaped by the real DNS decoder.
func TestPawsDNSCanonicalWildcardPreservesNativeWireDomainPredicate(t *testing.T) {
	previous, err := R.NewDomainRegexItem([]string{".*"})
	if err != nil {
		t.Fatal(err)
	}
	current, err := R.NewDomainRegexItem([]string{"(?i).+"})
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{".", "example.test.", "EXAMPLE.TEST.", "é.example.", "\n.", `a\000b.example.`, `\255.example.`} {
		t.Run(name, func(t *testing.T) {
			message := new(D.Msg)
			message.SetQuestion(name, D.TypeA)
			wire, err := message.Pack()
			if err != nil {
				t.Fatal(err)
			}
			decoded := new(D.Msg)
			if err = decoded.Unpack(wire); err != nil {
				t.Fatal(err)
			}
			domain := strings.TrimSuffix(strings.ToLower(decoded.Question[0].Name), ".")
			metadata := &adapter.InboundContext{Domain: domain, QueryType: D.TypeA}
			before, after := previous.Match(metadata), current.Match(metadata)
			if before != after || after != (domain != "") {
				t.Fatal("canonical expression changed actual DNS matcher behavior", name, decoded.Question[0].Name, before, after)
			}
		})
	}
}

func TestPawsDNSMatcherExpressionWildcards(t *testing.T) {
	expr, err := pawsDNSMatcherExpression("*")
	if err != nil || expr != "DOMAIN-REGEX,.+" {
		t.Fatalf("unexpected * expression: %q, err=%v", expr, err)
	}
	expr, err = pawsDNSMatcherExpression("+.msftconnecttest.com")
	if err != nil || expr != "DOMAIN-SUFFIX,msftconnecttest.com" {
		t.Fatalf("unexpected +. expression: %q, err=%v", expr, err)
	}
	cases := []struct {
		matcher string
		match   []string
		reject  []string
	}{
		{
			matcher: "stun.*.*",
			match:   []string{"stun.qq.com", "STUN.EXAMPLE.TEST"},
			reject:  []string{"stun.com", "stun.l.google.com", "a.stun.qq.com", ""},
		},
		{
			matcher: "stun.*.*.*",
			match:   []string{"stun.l.google.com"},
			reject:  []string{"stun.qq.com", "a.stun.l.google.com", ""},
		},
		{
			matcher: "+.stun.*.*",
			match:   []string{"stun.qq.com", "us.stun.qq.com", "a.b.stun.qq.com"},
			reject:  []string{"stun.com", ""},
		},
		{
			matcher: "time.*.edu.cn",
			match:   []string{"time.apple.edu.cn"},
			reject:  []string{"time.edu.cn", "time.a.b.edu.cn", ""},
		},
		{
			matcher: "*.lan",
			match:   []string{"foo.lan", "a.b.lan"},
			reject:  []string{"lan", ""},
		},
	}
	for _, tc := range cases {
		t.Run(tc.matcher, func(t *testing.T) {
			expr, err := pawsDNSMatcherExpression(tc.matcher)
			if err != nil {
				t.Fatalf("compile %q failed: %v", tc.matcher, err)
			}
			const prefix = "DOMAIN-REGEX,"
			if !strings.HasPrefix(expr, prefix) {
				t.Fatalf("expected DOMAIN-REGEX for %q, got %q", tc.matcher, expr)
			}
			item, err := R.NewDomainRegexItem([]string{"(?i)" + strings.TrimPrefix(expr, prefix)})
			if err != nil {
				t.Fatalf("NewDomainRegexItem failed for %q (%q): %v", tc.matcher, expr, err)
			}
			for _, domain := range tc.match {
				if !item.Match(&adapter.InboundContext{Domain: strings.ToLower(domain), QueryType: D.TypeA}) {
					t.Errorf("%q should match %q (expr=%q)", tc.matcher, domain, expr)
				}
			}
			for _, domain := range tc.reject {
				if item.Match(&adapter.InboundContext{Domain: strings.ToLower(domain), QueryType: D.TypeA}) {
					t.Errorf("%q should reject %q (expr=%q)", tc.matcher, domain, expr)
				}
			}
		})
	}
	for _, invalid := range []string{"", "stun..*", "a*b.example.com", "a?.example.com", "foo.+.bar"} {
		if expr, err := pawsDNSMatcherExpression(invalid); err == nil {
			t.Errorf("expected error for invalid matcher %q, got %q", invalid, expr)
		}
	}
}
